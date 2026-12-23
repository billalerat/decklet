//! What sensors say, wherever it comes from, and how it is written.

use serde::Serialize;

/// One sensor, now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    /// Stable: keys remember it.
    pub id: String,
    /// The part of the PC, then what is measured there.
    pub group: String,
    pub name: String,
    /// Written on a key.
    pub label: String,
    pub value: f32,
    /// "%", "°C", "W", "MHz", "B", "B/s", "s", "RPM", or anything else HWiNFO says.
    pub unit: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Sharing {
    /// HWiNFO is closed, or keeps its sensors to itself.
    #[default]
    None,
    /// Only the sensors ticked for its "Gadget".
    Some,
    /// All of them. The free version stops after 12 hours.
    All,
}

/// Whether Decklet reads the temperature and the power of the processor by itself: see `processor.rs`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    Ready,
    /// Made by an older version of Decklet.
    Old,
    Off,
    /// The PawnIO driver is not installed.
    NoDriver,
    #[default]
    Unsupported,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sensors {
    pub cpu_name: String,
    pub gpu_name: String,
    pub readings: Vec<Reading>,
    pub hwinfo: Sharing,
}

impl Sensors {
    pub fn get(&self, id: &str) -> Option<&Reading> {
        self.readings.iter().find(|reading| reading.id == id)
    }

    pub fn value(&self, id: &str) -> Option<f32> {
        self.get(id).map(|reading| reading.value)
    }

    pub fn text(&self, id: &str) -> Option<String> {
        self.get(id).map(Reading::text)
    }

    pub fn add(&mut self, id: &str, (group, name, label): (&str, &str, &str), value: Option<f32>, unit: &str) {
        let Some(value) = value.filter(|value| value.is_finite()) else { return };
        let [id, group, name, label, unit] = [id, group, name, label, unit].map(str::to_owned);
        self.readings.push(Reading { id, group, name, label, value, unit });
    }

    /// Adds what HWiNFO says. Its processor sensors also become those of Decklet, when it has none.
    pub fn add_hwinfo(&mut self, found: Vec<Measure>, sharing: Sharing) {
        if found.is_empty() {
            return;
        }
        self.hwinfo = sharing;
        let of_processor = |measure: &&Measure| measure.sensor.to_uppercase().starts_with("CPU [#");
        for (id, name, unit) in [("cpu.temp", "Température", "°C"), ("cpu.power", "Puissance", "W")] {
            if self.get(id).is_some() {
                continue;
            }
            let mut measures: Vec<_> = found.iter().filter(of_processor).filter(|measure| measure.unit == unit && !measure.has(NOT_A_MEASURE)).collect();
            // Intel says its temperature twice. This one does not jump.
            measures.sort_by_key(|measure| !measure.sensor.contains("Enhanced"));
            let whole = measures.iter().find(|measure| measure.has(WHOLE_CHIP));
            // Without a sensor for the whole chip, its hottest part.
            let value = whole.map(|measure| measure.value).or_else(|| (unit == "°C").then(|| measures.iter().map(|measure| measure.value).reduce(f32::max))?);
            self.add(id, ("Processeur", name, "CPU"), value, unit);
        }
        for Measure { sensor, label, value, unit, .. } in found {
            // By name: the same key works with both ways of sharing.
            let base = format!("hwinfo/{sensor}/{label}");
            let same = self.readings.iter().filter(|reading| reading.id == base || reading.id.strip_prefix(&base).is_some_and(|end| end.starts_with('#'))).count();
            let id = if same == 0 { base } else { format!("{base}#{}", same + 1) };
            self.readings.push(Reading { id, group: format!("HWiNFO · {sensor}"), name: label.clone(), label, value, unit });
        }
    }
}

/// How HWiNFO names the whole processor, in English and in French.
const WHOLE_CHIP: &[&str] = &["package", "tctl", "ppt", "entier", "totale"];
/// Limits, and how far the temperature is from the highest one.
const NOT_A_MEASURE: &[&str] = &["limit", "distance", "tjmax"];

/// A line of HWiNFO.
#[derive(Debug, Clone, PartialEq)]
pub struct Measure {
    pub sensor: String,
    pub label: String,
    /// Before HWiNFO translated it, or the user renamed it. Empty when it is not said.
    pub original: String,
    pub value: f32,
    pub unit: String,
}

impl Measure {
    fn has(&self, words: &[&str]) -> bool {
        let names = format!("{} {}", self.label, self.original).to_lowercase();
        words.iter().any(|word| names.contains(word))
    }
}

impl Reading {
    pub fn text(&self) -> String {
        write(self.value, &self.unit)
    }

    /// From 0 to 100, for a bar or a graph. None when the sensor has no end.
    pub fn share(&self) -> Option<f32> {
        matches!(self.unit.as_str(), "%" | "°C").then_some(self.value.clamp(0.0, 100.0))
    }
}

/// In French, as short as a key needs it.
pub fn write(value: f32, unit: &str) -> String {
    const KILO: f32 = 1024.0;
    let text = match unit {
        "%" => format!("{value:.0} %"),
        "°C" => format!("{value:.0}°"),
        "MHz" if value >= 1000.0 => format!("{:.1} GHz", value / 1000.0),
        "MHz" => format!("{value:.0} MHz"),
        "RPM" => format!("{value:.0} tr/min"),
        "Yes/No" | "Oui/Non" => if value == 0.0 { "Non" } else { "Oui" }.into(),
        "s" => return duration(value),
        "B" => size(value, ""),
        "KB" => size(value * KILO, ""),
        "MB" => size(value * KILO * KILO, ""),
        "GB" => size(value * KILO * KILO * KILO, ""),
        "B/s" => size(value, "/s"),
        "KB/s" => size(value * KILO, "/s"),
        "MB/s" => size(value * KILO * KILO, "/s"),
        "GB/s" => size(value * KILO * KILO * KILO, "/s"),
        "W" if value >= 10.0 => format!("{value:.0} W"),
        _ => {
            let digits = if value.abs() < 10.0 { 2 } else { usize::from(value.abs() < 100.0) };
            format!("{value:.digits$} {unit}").trim_end().to_owned()
        }
    };
    text.replace('.', ",")
}

fn size(bytes: f32, end: &str) -> String {
    let (mut value, mut unit) = (bytes, "o");
    for next in ["Ko", "Mo", "Go", "To"] {
        if value < 1000.0 {
            break;
        }
        (value, unit) = (value / 1024.0, next);
    }
    let digits = usize::from(value < 100.0 && matches!(unit, "Mo" | "Go" | "To"));
    format!("{value:.digits$} {unit}{end}")
}

fn duration(seconds: f32) -> String {
    let minutes = (seconds / 60.0) as u64;
    match (minutes / 1440, minutes / 60 % 24, minutes % 60) {
        (0, 0, minutes) => format!("{minutes} min"),
        (0, hours, minutes) => format!("{hours} h {minutes:02}"),
        (days, hours, _) => format!("{days} j {hours} h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_short_values() {
        for (value, unit, text) in [
            (48.4, "°C", "48°"),
            (5.2, "%", "5 %"),
            (5213.0, "MHz", "5,2 GHz"),
            (800.0, "MHz", "800 MHz"),
            (49.7, "W", "50 W"),
            (3.0, "W", "3,00 W"),
            (3.76e9, "B", "3,5 Go"),
            (6144.0, "B/s", "6 Ko/s"),
            (0.0, "B/s", "0 o/s"),
            (15460.0, "MB", "15,1 Go"),
            (31800.0, "s", "8 h 50"),
            (200000.0, "s", "2 j 7 h"),
            (1.234, "V", "1,23 V"),
            (1200.0, "RPM", "1200 tr/min"),
            (1.0, "Yes/No", "Oui"),
            (57.0, "x", "57,0 x"),
        ] {
            assert_eq!(write(value, unit), text);
        }
    }

    #[test]
    fn finds_the_processor_in_hwinfo() {
        let line = |sensor: &str, label: &str, value, unit: &str| Measure { sensor: sensor.into(), label: label.into(), original: String::new(), value, unit: unit.into() };
        let mut sensors = Sensors::default();
        sensors.add_hwinfo(
            vec![
                line("GPU [#0]: NVIDIA", "GPU Package", 60.0, "°C"),
                line("CPU [#0]: Intel Core i5-14600K: DTS", "Core Max", 61.0, "°C"),
                line("CPU [#0]: Intel Core i5-14600K: Enhanced", "CPU Package", 57.0, "°C"),
                line("CPU [#0]: Intel Core i5-14600K: Enhanced", "CPU Package Power", 50.0, "W"),
                line("GIGABYTE", "Fan", 900.0, "RPM"),
                line("GIGABYTE", "Fan", 700.0, "RPM"),
            ],
            Sharing::All,
        );
        assert_eq!((sensors.value("cpu.temp"), sensors.value("cpu.power")), (Some(57.0), Some(50.0)));
        assert_eq!((sensors.value("hwinfo/GIGABYTE/Fan"), sensors.value("hwinfo/GIGABYTE/Fan#2")), (Some(900.0), Some(700.0)));

        // The same processor, with HWiNFO in French.
        let chip = "CPU [#0]: Intel Core i5-14600K";
        let (dts, enhanced) = (format!("{chip}: DTS"), format!("{chip}: Enhanced"));
        let mut french = Sensors::default();
        french.add_hwinfo(
            vec![
                line(&dts, "Distance du cœur à TjMAX", 58.0, "°C"),
                line(&dts, "CPU Entier", 50.0, "°C"),
                line(&dts, "Cœur max", 50.0, "°C"),
                line(&enhanced, "CPU Entier", 43.0, "°C"),
                line(&enhanced, "Limite de puissance PL1 (Static)", 181.0, "W"),
                line(&enhanced, "Consommation d'énergie totale du processeur", 48.9, "W"),
                line(&enhanced, "IA Cores Consommation d'énergie", 47.4, "W"),
            ],
            Sharing::Some,
        );
        assert_eq!((french.value("cpu.temp"), french.value("cpu.power")), (Some(43.0), Some(48.9)));

        let mut without_whole = Sensors::default();
        without_whole.add_hwinfo(vec![line("CPU [#0]: X", "Core 0 Distance to TjMAX", 58.0, "°C"), line("CPU [#0]: X", "Core 0", 50.0, "°C"), line("CPU [#0]: X", "Core 1", 55.0, "°C")], Sharing::Some);
        assert_eq!(without_whole.value("cpu.temp"), Some(55.0));
    }
}
