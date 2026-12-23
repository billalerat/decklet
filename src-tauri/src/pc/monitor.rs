//! The "État du PC" key: one sensor, a few bars, or a whole board.

use std::{collections::VecDeque, sync::Arc};

use serde::Deserialize;

use super::readings::{Sensors, Sharing};
use crate::model::{Board, Chip, Display, Gauge, Size, Traffic, Widget};

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// "all", "dashboard", or the id of a sensor.
    sensor: String,
    /// The name of this sensor, for when nothing gives its value.
    name: String,
}

/// What the board needs to be readable.
const SMALLEST_BOARD: Size = Size { columns: 3, rows: 2 };
/// Below this, a quiet network would look busy: one megabyte per second fills the graph.
const BUSY: f32 = 1024.0 * 1024.0;

pub fn display(settings: &Settings, size: Size, history: &VecDeque<Arc<Sensors>>) -> Display {
    let last = history.back().cloned().unwrap_or_default();
    let is_large = size.columns >= SMALLEST_BOARD.columns && size.rows >= SMALLEST_BOARD.rows;
    let widget = match settings.sensor.as_str() {
        "dashboard" if is_large => Widget::Board(board(&last, history)),
        "" | "all" | "dashboard" => {
            let gauges = [("CPU", "cpu.load"), ("GPU", "gpu.load"), ("RAM", "ram.load"), ("Temp", "gpu.temp")];
            Widget::Monitor { gauges: gauges.map(|(name, id)| gauge(name, id, &last)).into(), history: Vec::new() }
        }
        id => {
            let id = full_id(id);
            let name = last.get(id).map_or(settings.name.as_str(), |reading| &reading.label);
            Widget::Monitor { gauges: vec![gauge(name, id, &last)], history: graph(id, history, 0.0) }
        }
    };
    Display { widget: Some(widget), ..Display::default() }
}

/// Keys made before version 1.1 use short names.
fn full_id(id: &str) -> &str {
    match id {
        "cpu" => "cpu.load",
        "gpu" => "gpu.load",
        "memory" => "ram.load",
        "gpuTemperature" => "gpu.temp",
        id => id,
    }
}

fn gauge(name: &str, id: &str, sensors: &Sensors) -> Gauge {
    let reading = sensors.get(id);
    Gauge {
        name: name.into(),
        value: reading.and_then(|reading| reading.share()).map(f32::round),
        text: reading.map_or_else(|| "–".into(), |reading| reading.text()),
    }
}

/// From 0 to 100. A sensor without an end fills the graph with its own highest value, or `least`.
fn graph(id: &str, history: &VecDeque<Arc<Sensors>>, least: f32) -> Vec<u8> {
    let readings: Vec<_> = history.iter().filter_map(|sensors| sensors.get(id)).collect();
    let highest = readings.iter().map(|reading| reading.value).fold(least, f32::max);
    let lowest = readings.iter().map(|reading| reading.value).fold(f32::MAX, f32::min);
    // A flat line at the top of the key would say nothing.
    if least == 0.0 && lowest > highest * 0.97 && readings.iter().any(|reading| reading.share().is_none()) {
        return Vec::new();
    }
    let share = |value: f32| if highest > 0.0 { 90.0 * value.max(0.0) / highest } else { 0.0 };
    readings.iter().map(|reading| reading.share().unwrap_or_else(|| share(reading.value)).round() as u8).collect()
}

fn board(last: &Sensors, history: &VecDeque<Arc<Sensors>>) -> Board {
    let texts = |ids: &[&str]| ids.iter().filter_map(|id| last.text(id)).collect();
    let chip = |name: &str, part: &str, details: &[&str]| Chip {
        name: name.into(),
        load: last.value(&format!("{part}.load")).map(f32::round),
        temperature: last.value(&format!("{part}.temp")).map(f32::round),
        details: texts(details),
    };
    let of = |used: &str, total: &str| Some(format!("{} / {}", last.text(used)?, last.text(total)?));
    let mut bars = vec![Gauge { text: of("ram.used", "ram.total").unwrap_or_else(|| "–".into()), ..gauge("RAM", "ram.load", last) }];
    let drives = last.readings.iter().filter(|reading| reading.id.starts_with("disk.") && reading.id.ends_with(".load"));
    bars.extend(drives.take(2).map(|used| Gauge {
        name: used.label.clone(),
        value: used.share().map(f32::round),
        text: last.text(&used.id.replace(".load", ".free")).map_or_else(|| used.text(), |free| format!("{free} libres")),
    }));
    Board {
        cpu: chip(&last.cpu_name, "cpu", &["cpu.power", "cpu.clock"]),
        gpu: chip(&last.gpu_name, "gpu", &["gpu.power", "vram.used"]),
        bars,
        traffic: Traffic {
            down: last.text("net.down").unwrap_or_else(|| "–".into()),
            up: last.text("net.up").unwrap_or_else(|| "–".into()),
            history: graph("net.down", history, BUSY),
        },
        uptime: last.text("uptime").unwrap_or_default(),
        needs_hwinfo: last.hwinfo == Sharing::None,
    }
}
