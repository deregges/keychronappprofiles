// Keychron Launcher HID logger: paste into the Launcher's DevTools console.
// Records every report the page sends to / receives from the device. Sends nothing itself.
(() => {
  if (window.__hidlog) { console.log('[HIDLOG] already installed'); return; }
  const log = window.__hidlog = [];
  const hex = (d) => Array.from(new Uint8Array(d.buffer ? d.buffer.slice(d.byteOffset, d.byteOffset + d.byteLength) : d))
    .map(b => b.toString(16).padStart(2, '0')).join(' ');
  const devId = (d) => `${d.vendorId.toString(16)}:${d.productId.toString(16)}`;
  const watched = new WeakSet();
  const watch = (dev) => {
    if (watched.has(dev)) return; watched.add(dev);
    dev.addEventListener('inputreport', (e) => {
      log.push({ t: Date.now(), dir: 'IN', dev: devId(dev), id: e.reportId, data: hex(e.data) });
    });
  };
  const P = HIDDevice.prototype;
  for (const [name, dir] of [['sendReport', 'OUT'], ['sendFeatureReport', 'FEAT_OUT']]) {
    const orig = P[name];
    P[name] = function (id, data) {
      watch(this);
      log.push({ t: Date.now(), dir, dev: devId(this), id, data: hex(data) });
      return orig.call(this, id, data);
    };
  }
  const origRecv = P.receiveFeatureReport;
  P.receiveFeatureReport = async function (id) {
    watch(this);
    const r = await origRecv.call(this, id);
    log.push({ t: Date.now(), dir: 'FEAT_IN', dev: devId(this), id, data: hex(r) });
    return r;
  };
  // Mark a moment in the log, e.g. mark('slot 1')
  window.mark = (label) => { log.push({ t: Date.now(), dir: 'MARK', label }); console.log('[HIDLOG] mark', label, '@', log.length); };
  // Save the log as a file
  window.saveHidLog = () => {
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([JSON.stringify(log, null, 1)], { type: 'application/json' }));
    a.download = 'keychron-hidlog.json'; a.click();
  };
  console.log('[HIDLOG] installed. Use mark("label") between actions, then saveHidLog().');
})();
