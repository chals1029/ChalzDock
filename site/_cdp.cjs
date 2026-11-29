const { spawn } = require('child_process');
const fs = require('fs');

(async () => {
  const srv = spawn('npx', ['vite', 'preview', '--port', '4173', '--host', '127.0.0.1'], { cwd: 'D:\\ChalzDock\\site', shell: true });
  const edge = spawn('C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe', ['--headless=new', '--disable-gpu', '--remote-debugging-port=9231', 'about:blank']);
  await new Promise(r => setTimeout(r, 2500));
  try {
    const targets = await (await fetch('http://127.0.0.1:9231/json/list')).json();
    const pageTarget = targets.find(t => t.type === 'page') || targets[0];
    const ws = new WebSocket(pageTarget.webSocketDebuggerUrl);
    await new Promise(res => ws.addEventListener('open', res));
    let id = 1;
    const call = (method, params = {}) => new Promise((resolve, reject) => {
      const mid = id++;
      const h = (ev) => {
        const msg = JSON.parse(ev.data);
        if (msg.id === mid) {
          ws.removeEventListener('message', h);
          if (msg.error) reject(msg.error); else resolve(msg.result);
        }
      };
      ws.addEventListener('message', h);
      ws.send(JSON.stringify({ id: mid, method, params }));
    });
    await call('Page.enable');
    await call('Runtime.enable');
    await call('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
    await call('Page.navigate', { url: 'http://127.0.0.1:4173/' });
    await new Promise(r => setTimeout(r, 2000));
    const sw = await call('Runtime.evaluate', { expression: 'document.documentElement.scrollWidth + " vs " + window.innerWidth' });
    console.log('mobile metrics:', sw.result.value);
    const shot = await call('Page.captureScreenshot', { format: 'png', captureBeyondViewport: true });
    fs.writeFileSync('C:\\Users\\charl\\.gemini\\antigravity-acp\\brain\\18d813dd-8e6e-46dc-ba23-7d90fe83a9af\\scratch\\site_mobile_real.png', Buffer.from(shot.data, 'base64'));
    ws.close();
  } finally {
    edge.kill();
    srv.kill();
  }
})();
