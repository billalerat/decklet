(() => {
  const args = __ARGUMENTS__;
  // Some pages define the function a little late, from a module or another script.
  const connect = (attempts) => {
    if (typeof connectElgatoStreamDeckSocket === 'function') connectElgatoStreamDeckSocket(...args);
    else if (attempts > 0) setTimeout(connect, 50, attempts - 1);
    else console.warn('connectElgatoStreamDeckSocket is missing');
  };
  addEventListener('load', () => connect(100));

  if (parent === window) return;
  // The editor gives the frame the height of its content.
  let last = 0;
  const report = () => {
    const bottoms = [...document.body.children].map((child) => child.getBoundingClientRect().bottom + scrollY);
    const height = Math.ceil(Math.max(0, ...bottoms)) + 12;
    if (height !== last) parent.postMessage({ type: 'decklet-height', height: (last = height) }, '*');
  };
  addEventListener('load', () => {
    report();
    new ResizeObserver(report).observe(document.body);
    new MutationObserver(report).observe(document.body, { subtree: true, childList: true, attributes: true });
  });
})();
