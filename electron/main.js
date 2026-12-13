// Arabic Church Assistant — desktop app. Opens the operator console in its own window, puts the display full screen
// on the projector, runs the local server (for OBS and other PCs) and keeps the speech engine running.
'use strict';
const { app, BrowserWindow, Menu, Tray, screen, ipcMain, dialog, powerSaveBlocker, powerMonitor, shell, nativeImage, session } = require('electron');
const path = require('path');
const fs = require('fs');

const ROOT = path.join(__dirname, '..');
const ICON = path.join(__dirname, 'icon.png');
const MAC = process.platform === 'darwin';

if (process.platform === 'win32') app.setAppUserModelId('ArabicChurchAssistant.Desktop');
app.commandLine.appendSwitch('disable-background-timer-throttling');
app.commandLine.appendSwitch('disable-renderer-backgrounding');
app.commandLine.appendSwitch('autoplay-policy', 'no-user-gesture-required');

if (!app.requestSingleInstanceLock()) { app.quit(); process.exit(0); }

// The Mac app can't write inside itself (Arabic Church Assistant.app): its settings, history, logs and recordings are in
// ~/Library/Application Support/Arabic Church Assistant/data, which gets the Bibles, fonts and song list it comes with
// (not Tasbe7na's songs.db nor the channels every video database gets: those are read where they are, in the app).
if (MAC && app.isPackaged && !process.env.VF_DATA_DIR) {
  const dir = path.join(app.getPath('userData'), 'data');
  const seed = (from, to) => {
    fs.mkdirSync(to, { recursive: true });
    for (const e of fs.readdirSync(from, { withFileTypes: true })) {
      const s = path.join(from, e.name), d = path.join(to, e.name);
      if (e.name === 'songs.db' || e.name === 'songs-given.json') continue;
      if (e.isDirectory()) seed(s, d); else if (!fs.existsSync(d)) fs.copyFileSync(s, d);
    }
  };
  try { seed(path.join(ROOT, 'data'), dir); } catch (e) { console.error('Could not set up ' + dir + ': ' + e.message); }
  process.env.VF_DATA_DIR = dir;
}

// An update downloaded while the app last ran (updater.js) goes in now, before anything else is loaded; the app then
// starts again on the new files. (A Mac's new app normally went in as the app closed, below: this is for when it
// couldn't then. The app is asked to open again before it is swapped, so the program that opens it is this one's own.)
try {
  const U = require(path.join(ROOT, 'updater.js')), DATA = process.env.VF_DATA_DIR || path.join(ROOT, 'data');
  if (MAC) {
    if (app.isPackaged && U.macStaged(DATA, ROOT)) {
      app.releaseSingleInstanceLock(); app.relaunch();
      try { U.applyStagedMac({ ROOT, DATA }); } finally { app.exit(0); process.exit(0); }   // (if it can't, this same app opens again and says why)
    }
  } else {
    const put = U.applyStaged({ ROOT, DATA });
    if (put && put.relaunch) { app.releaseSingleInstanceLock(); app.relaunch(); app.exit(0); process.exit(0); }
  }
} catch (e) { console.error('Update: ' + e.message); }

const server = require(path.join(ROOT, 'server.js'));
let base = 'http://localhost:5050';
let consoleWin = null, displayWin = null, settingsWin = null, tray = null, sleepBlock = null, quitting = false;
// what happens to the app itself goes into the day's log (data\logs), next to the speech engine's
const note = msg => { console.log(msg); try { server.logLine('app', msg); } catch { /* the log is a nice-to-have */ } };
process.on('uncaughtExceptionMonitor', e => { try { server.logLine('app', 'ERROR ' + ((e && e.stack) || e)); } catch { /* ignore */ } });

function icon() { try { return nativeImage.createFromPath(ICON); } catch { return undefined; } }

// ------------------------------------------------------------------ console
function createConsole() {
  // on the screen chosen for the controls (Display options), when it is there; else the main screen
  const want = String(server.getSettings().consoleDisplayId || '');
  const on = (want && screen.getAllDisplays().find(d => String(d.id) === want)) || screen.getPrimaryDisplay();
  const wa = on.workArea, width = Math.min(1560, wa.width), height = Math.min(980, wa.height);
  consoleWin = new BrowserWindow({
    x: wa.x + Math.round((wa.width - width) / 2), y: wa.y + Math.round((wa.height - height) / 2),
    width, height, minWidth: 980, minHeight: 640,
    title: 'Arabic Church Assistant', icon: icon(), backgroundColor: '#0f1115', show: false, autoHideMenuBar: true,
    webPreferences: { preload: path.join(__dirname, 'preload.js'), backgroundThrottling: false, contextIsolation: true, sandbox: false },
  });
  consoleWin.setMenuBarVisibility(false);
  consoleWin.once('ready-to-show', () => { consoleWin.maximize(); consoleWin.show(); });
  consoleWin.loadURL(base + '/');
  consoleWin.webContents.setWindowOpenHandler(({ url }) => {
    if (url.startsWith(base + '/display')) { openDisplay(); return { action: 'deny' }; }
    // Settings opens once: pressed again, the window already open comes to the front (1 Dec 2026: each press opened another)
    if (url.startsWith(base + '/settings') && settingsWin && !settingsWin.isDestroyed()) {
      if (url !== settingsWin.webContents.getURL()) settingsWin.loadURL(url);
      if (settingsWin.isMinimized()) settingsWin.restore();
      settingsWin.focus();
      return { action: 'deny' };
    }
    if (url.startsWith(base)) return { action: 'allow', overrideBrowserWindowOptions: { width: 1280, height: 900, title: 'Arabic Church Assistant — Settings', icon: icon(), autoHideMenuBar: true, backgroundColor: '#0f1115', webPreferences: { preload: path.join(__dirname, 'preload.js'), backgroundThrottling: false } } };
    shell.openExternal(url);
    return { action: 'deny' };
  });
  consoleWin.webContents.on('did-create-window', (win, d) => {
    if (!String(d.url || '').startsWith(base + '/settings')) return;
    settingsWin = win;
    win.on('closed', () => { if (settingsWin === win) settingsWin = null; });
  });
  consoleWin.webContents.on('will-navigate', (e, url) => { if (!url.startsWith(base)) { e.preventDefault(); shell.openExternal(url); } });
  consoleWin.webContents.on('render-process-gone', (e, d) => {
    if (quitting) return;
    note('Console page crashed (' + d.reason + '); reloading it.');
    setTimeout(() => { if (consoleWin && !consoleWin.isDestroyed()) consoleWin.reload(); }, 1000);
  });
  consoleWin.webContents.on('unresponsive', () => note('Console page is not responding…'));
  consoleWin.webContents.on('responsive', () => note('Console page is responding again.'));
  // closing the console asks first, in the console's own look (8 Dec 2026, the user: "change the "Quit Arabic Church
  // Assistant" to something that looks better and built in"); Windows' own box only when the page does not answer
  consoleWin.on('close', e => {
    if (quitting) return;
    e.preventDefault();
    askQuit();
  });
  consoleWin.on('session-end', () => { quitting = true; });       // (Windows shutting down or signing out: no question)
  consoleWin.on('closed', () => { consoleWin = null; if (quitting) app.quit(); });
}
let quitAsked = null;              // the console's question is up: its answer comes back through vf:quit-answer
function askQuit() {
  if (!consoleWin || consoleWin.isDestroyed()) return;
  const listening = !!(server.speech && server.speech.listening), wc = consoleWin.webContents;
  if (wc.isLoading() || wc.isCrashed()) return nativeAskQuit(listening);
  const asked = quitAsked = { acked: false };
  wc.send('vf:ask-quit', { listening });
  setTimeout(() => { if (quitAsked === asked && !asked.acked) { quitAsked = null; nativeAskQuit(listening); } }, 1500);
}
function nativeAskQuit(listening) {
  if (!consoleWin || consoleWin.isDestroyed()) return;
  const choice = dialog.showMessageBoxSync(consoleWin, {
    type: 'question', buttons: ['Quit Arabic Church Assistant', 'Cancel'], defaultId: listening ? 1 : 0, cancelId: 1,
    title: 'Arabic Church Assistant', message: listening ? 'Arabic Church Assistant is listening. Stop listening and quit?' : 'Quit Arabic Church Assistant?',
    detail: 'The display window and the display links (OBS, other PCs) close too.',
  });
  if (choice === 0) { quitting = true; consoleWin.close(); }
}
const fromConsole = e => consoleWin && !consoleWin.isDestroyed() && e.sender === consoleWin.webContents;
ipcMain.on('vf:quit-ack', e => { if (quitAsked && fromConsole(e)) quitAsked.acked = true; });
ipcMain.on('vf:quit-answer', (e, yes) => {
  if (!fromConsole(e)) return;
  quitAsked = null;
  if (yes) { quitting = true; consoleWin.close(); }
});

// ------------------------------------------------------------------ display (projector)
// The screens, numbered from the left (the numbers "Show each screen's number" puts on them), and which of them has the
// controls (the console) and the display
function displays() {
  const primary = screen.getPrimaryDisplay();
  const all = screen.getAllDisplays().slice().sort((a, b) => a.bounds.x - b.bounds.x || a.bounds.y - b.bounds.y);
  const on = w => (w && !w.isDestroyed() ? screen.getDisplayMatching(w.getBounds()).id : null);
  const cons = on(consoleWin) || primary.id, disp = on(displayWin) || targetDisplay().id;
  return all.map((d, i) => ({
    id: String(d.id), number: i + 1, primary: d.id === primary.id, width: d.size.width, height: d.size.height,
    label: `${d.label || 'Screen ' + (i + 1)} — ${d.size.width}×${d.size.height}${d.id === primary.id ? ' (main screen)' : ''}`,
    bounds: d.bounds, console: d.id === cons, display: d.id === disp,
  }));
}
// Display options (13 Dec 2026, the user: «a "Display Options" which can quickly change the screens to extend instead of
// mirroring the display, and selecting which screen the controls are on and the projector screen goes on»)
// The controls to another screen: maximized there (the display then goes where it should, it may share it now)
function placeConsole(id) {
  if (!consoleWin || consoleWin.isDestroyed()) return false;
  const d = screen.getAllDisplays().find(x => String(x.id) === String(id));
  if (!d) return false;
  if (consoleWin.isFullScreen()) consoleWin.setFullScreen(false);
  if (consoleWin.isMinimized()) consoleWin.restore();
  consoleWin.unmaximize();
  const wa = d.workArea, w = Math.min(1560, wa.width), h = Math.min(980, wa.height);
  consoleWin.setBounds({ x: wa.x + Math.round((wa.width - w) / 2), y: wa.y + Math.round((wa.height - h) / 2), width: w, height: h });
  consoleWin.maximize();
  consoleWin.focus();
  placeDisplay();
  return true;
}
// Windows' own Extend / Duplicate (what Win+P does), by its DisplaySwitch program
function screenMode(mode) {
  const arg = { extend: '/extend', clone: '/clone' }[mode];
  if (!arg || process.platform !== 'win32') return false;
  const exe = path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'DisplaySwitch.exe');
  require('child_process').execFile(exe, [arg], { windowsHide: true }, err => { if (err) note('Screens: DisplaySwitch did not run (' + err.message + ').'); });
  note(`Screens: ${mode === 'extend' ? 'Extend' : 'Duplicate'} (Windows' DisplaySwitch ${arg}).`);
  return true;
}
// Each screen's number, big in its middle, for three seconds (over the display's full screen too)
let numberWins = [];
function showScreenNumbers() {
  for (const w of numberWins) if (!w.isDestroyed()) w.destroy();
  numberWins = [];
  const all = screen.getAllDisplays();
  for (const s of displays()) {
    const d = all.find(x => String(x.id) === s.id);
    if (!d) continue;
    const W = 300, H = 300;
    const w = new BrowserWindow({ x: d.bounds.x + Math.round((d.bounds.width - W) / 2), y: d.bounds.y + Math.round((d.bounds.height - H) / 2), width: W, height: H,
      frame: false, transparent: true, resizable: false, movable: false, focusable: false, skipTaskbar: true, show: false, hasShadow: false,
      webPreferences: { sandbox: true, contextIsolation: true } });
    w.setAlwaysOnTop(true, 'screen-saver');
    w.setIgnoreMouseEvents(true);
    const html = '<!doctype html><meta charset="utf-8"><body style="margin:0;height:100vh;display:flex;flex-direction:column;align-items:center;justify-content:center;' +
      'background:rgba(15,17,21,.9);border:3px solid #d9b26a;border-radius:32px;box-sizing:border-box;color:#d9b26a;font-family:Segoe UI,system-ui,sans-serif">' +
      `<div style="font-size:170px;font-weight:700;line-height:1">${s.number}</div><div style="font-size:20px;color:#ddd">${s.width}×${s.height}</div></body>`;
    w.loadURL('data:text/html;charset=utf-8,' + encodeURIComponent(html));
    w.once('ready-to-show', () => { if (!w.isDestroyed()) w.showInactive(); });
    numberWins.push(w);
  }
  setTimeout(() => { for (const w of numberWins) if (!w.isDestroyed()) w.destroy(); numberWins = []; }, 3000);
  return true;
}
// The screen to use: the one chosen in Settings, else the projector (a screen that isn't the main one)
function targetDisplay() {
  const all = screen.getAllDisplays();
  const want = String(server.getSettings().displayId || '');
  const chosen = want && all.find(d => String(d.id) === want);
  if (chosen) return chosen;
  const primary = screen.getPrimaryDisplay();
  const consoleDisp = consoleWin && !consoleWin.isDestroyed() ? screen.getDisplayMatching(consoleWin.getBounds()) : primary;
  return all.find(d => d.id !== consoleDisp.id && d.id !== primary.id) || all.find(d => d.id !== consoleDisp.id) || primary;
}
// Is the display on a screen of its own (the projector)? Then it is full screen without a frame; sharing the
// console's screen, it is a normal window with a title bar, so it can be moved and resized.
function displayOwnScreen() {
  const d = targetDisplay();
  const consoleDisp = consoleWin && !consoleWin.isDestroyed() ? screen.getDisplayMatching(consoleWin.getBounds()) : screen.getPrimaryDisplay();
  return { d, own: d.id !== consoleDisp.id };
}
function placeDisplay() {
  if (!displayWin || displayWin.isDestroyed()) return;
  const { d, own } = displayOwnScreen();
  if (own !== displayWin.vfOwn && server.getScreen().type !== 'video') {   // projector plugged in or out: make the window again
    const w = displayWin;
    displayWin = null;
    w.removeAllListeners('closed');
    w.destroy();
    openDisplay();
    return;
  }
  const win = displayWin, here = screen.getDisplayMatching(win.getBounds()).id === d.id;
  if (own) {
    // Full screen on its own screen already: left as it is. (This used to leave full screen and go back in every time. On a
    // Mac that takes the window out of its own Space and back, which the Mac then tells as a change of the screens, which
    // placed the display again: 3.4.28 on a Mac with a projector went round that every second and the console was stuck,
    // 13 Dec 2026, the user: «it keeps showing the presentation screen on the second screen then it's like it gets
    // disconnected, shows the background, and shows the screen again».)
    if (here && win.isFullScreen()) return;
    const go = () => { win.setBounds(d.bounds); win.setFullScreen(true); };
    if (win.isFullScreen()) leaveFullScreen(win, go); else go();
  } else {
    const go = () => {
      const w = Math.round(d.workArea.width * 0.5), h = Math.round(w * 9 / 16);
      win.setBounds({ x: d.workArea.x + d.workArea.width - w - 20, y: d.workArea.y + 20, width: w, height: h });
    };
    if (win.isFullScreen()) leaveFullScreen(win, go); else go();
  }
}
// Leave full screen, then fn: a Mac leaves it in its own time (an animation, out of the window's own Space), and moving the
// window before then is lost; Windows says so at once. (If it never says so, fn after a second and a half all the same.)
function leaveFullScreen(win, fn) {
  let done = false;
  const run = () => { if (done) return; done = true; win.removeListener('leave-full-screen', run); if (!win.isDestroyed()) fn(); };
  win.once('leave-full-screen', run);
  win.setFullScreen(false);
  setTimeout(run, 1500);
}
function openDisplay() {
  if (displayWin && !displayWin.isDestroyed()) { placeDisplay(); displayWin.showInactive(); return true; }
  const { own } = displayOwnScreen();
  displayWin = new BrowserWindow({
    title: 'Arabic Church Assistant — Display', icon: icon(), backgroundColor: '#000000', frame: !own, show: false, autoHideMenuBar: true,
    webPreferences: { preload: path.join(__dirname, 'preload.js'), backgroundThrottling: false, contextIsolation: true, sandbox: false },
  });
  displayWin.vfOwn = own;
  displayWin.setMenuBarVisibility(false);
  displayWin.loadURL(base + '/display?video=1&desktop=1');
  displayWin.once('ready-to-show', () => { placeDisplay(); displayWin.showInactive(); if (consoleWin) consoleWin.focus(); });
  displayWin.webContents.on('render-process-gone', (e, d) => {
    if (quitting) return;
    note('Display page crashed (' + ((d && d.reason) || '?') + '); reloading it.');
    setTimeout(() => { if (displayWin && !displayWin.isDestroyed()) displayWin.reload(); }, 800);
  });
  displayWin.on('closed', () => { displayWin = null; if (!quitting) note('The display window was closed.'); notify(); });
  note('The display window was opened (' + (own ? 'full screen on its own screen' : 'in a window: there is one screen') + ').');
  displayWin.on('enter-full-screen', notify);
  displayWin.on('leave-full-screen', notify);
  notify();
  return true;
}
function closeDisplay() { if (displayWin && !displayWin.isDestroyed()) displayWin.close(); }
function notify() {
  const st = { open: !!(displayWin && !displayWin.isDestroyed()), fullscreen: !!(displayWin && !displayWin.isDestroyed() && displayWin.isFullScreen()) };
  if (consoleWin && !consoleWin.isDestroyed()) consoleWin.webContents.send('display-state', st);
  updateTray();
}

// ------------------------------------------------------------------ tray
function updateTray() {
  if (!tray) return;
  const open = !!(displayWin && !displayWin.isDestroyed());
  const listening = !!(server.speech && server.speech.listening);
  tray.setToolTip('Arabic Church Assistant' + (listening ? ' — listening' : ''));
  tray.setContextMenu(Menu.buildFromTemplate([
    { label: 'Show the console', click: () => { if (consoleWin) { consoleWin.show(); consoleWin.focus(); } } },
    { label: open ? 'Close the display' : 'Open the display', click: () => (open ? closeDisplay() : openDisplay()) },
    { label: listening ? 'Stop listening' : 'Start listening', click: () => server.speech.setListening(!listening) },
    { type: 'separator' },
    { label: 'Quit Arabic Church Assistant', click: () => { quitting = true; app.quit(); } },
  ]));
}

// ------------------------------------------------------------------ IPC from the pages (preload.js)
ipcMain.handle('vf:displays', () => displays());
ipcMain.handle('vf:console-to', (e, id) => placeConsole(id));
ipcMain.handle('vf:screen-mode', (e, mode) => screenMode(mode));
ipcMain.handle('vf:screen-numbers', () => showScreenNumbers());
ipcMain.handle('vf:display-open', () => openDisplay());
ipcMain.handle('vf:display-close', () => { closeDisplay(); return true; });
ipcMain.handle('vf:display-state', () => ({ open: !!(displayWin && !displayWin.isDestroyed()), fullscreen: !!(displayWin && !displayWin.isDestroyed() && displayWin.isFullScreen()) }));
ipcMain.handle('vf:display-fullscreen', () => {
  if (!displayWin || displayWin.isDestroyed()) return false;
  displayWin.setFullScreen(!displayWin.isFullScreen());
  return displayWin.isFullScreen();
});
ipcMain.handle('vf:pick-file', async () => {
  const r = await dialog.showOpenDialog(consoleWin, {
    title: 'Test with a recording or video', properties: ['openFile'],
    filters: [{ name: 'Audio and video', extensions: ['mp3', 'm4a', 'wav', 'mp4', 'mkv', 'mov', 'aac', 'ogg', 'opus', 'webm', 'wma', 'flac', 'avi', 'wmv'] }, { name: 'All files', extensions: ['*'] }],
  });
  return r.canceled || !r.filePaths.length ? null : r.filePaths[0];
});
ipcMain.handle('vf:open-external', (e, url) => { if (/^https:\/\//.test(String(url))) shell.openExternal(String(url)); return true; });
// one of the app's own pages in the PC's browser (8 Dec 2026: Cast the display; the app's windows cannot cast)
ipcMain.handle('vf:open-in-browser', (e, p) => { if (/^\/[\w\-/?=&.]*$/.test(String(p)) && !String(p).startsWith('//')) shell.openExternal(base + String(p)); return true; });
// Settings → Show the tutorial again (7 Dec 2026, the user): Settings closes and the tutorial plays over the console
ipcMain.handle('vf:tutorial', () => {
  if (!consoleWin || consoleWin.isDestroyed()) return false;
  if (consoleWin.isMinimized()) consoleWin.restore();
  consoleWin.show(); consoleWin.focus();
  consoleWin.webContents.send('vf:tutorial');
  setImmediate(() => { if (settingsWin && !settingsWin.isDestroyed()) settingsWin.close(); });
  return true;
});
ipcMain.handle('vf:open-folder', (e, which) => {
  const data = server.DATA || path.join(ROOT, 'data');
  const dirs = { history: path.join(data, 'history'), logs: path.join(data, 'logs'), recordings: path.join(data, 'recordings'),
    app: ROOT, engine: path.join(ROOT, 'engine') };
  const d = dirs[which] || ROOT;
  fs.mkdirSync(d, { recursive: true });
  shell.openPath(d);
  return true;
});
ipcMain.handle('vf:info', () => ({ version: server.VERSION, electron: process.versions.electron, root: ROOT }));

// ------------------------------------------------------------------ start
// The shortcut in the app's folder (it comes in the download) leads into bin\ by a path relative to itself, so it works
// wherever the folder is unzipped; but until it also holds the full path, Windows shows it without the app's icon. Made
// again once for each place the folder is in (electron\shortcut.ps1 keeps the relative path too).
function fixFolderShortcut() {
  const exe = process.execPath, lnk = path.join(ROOT, 'Arabic Church Assistant.lnk'), mark = path.join(ROOT, 'bin', 'shortcut.txt');
  if (process.platform !== 'win32' || !/Arabic Church Assistant\.exe$/i.test(exe)) return;
  // Since 3.4.6 the download has a small program at the top of the folder in its place (electron\launcher.cs), which
  // works wherever the folder is: the shortcut an older download left beside it goes.
  if (fs.existsSync(path.join(ROOT, 'Arabic Church Assistant.exe'))) {
    if (fs.existsSync(lnk)) { try { fs.unlinkSync(lnk); } catch { /* in use: next time */ } }
    return;
  }
  try { if (!fs.existsSync(lnk) || fs.readFileSync(mark, 'utf8') === exe) return; } catch { /* not made here yet */ }
  require('child_process').execFile('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File',
    path.join(__dirname, 'shortcut.ps1'), '-Link', lnk, '-Target', exe, '-Icon', path.join(__dirname, 'icon.ico')], { windowsHide: true }, err => {
    if (!err) { try { fs.writeFileSync(mark, exe); } catch { /* next time */ } }
  });
}

app.whenReady().then(async () => {
  // the pages are this app's own (localhost): allow the microphone, full screen and autoplay without asking
  const ok = url => /^http:\/\/(localhost|127\.0\.0\.1)(:\d+)?\//.test(url || '');
  session.defaultSession.setPermissionRequestHandler((wc, perm, cb, details) => cb(ok(details.requestingUrl || wc.getURL()) || perm === 'fullscreen'));
  session.defaultSession.setPermissionCheckHandler((wc, perm, origin) => ok(origin + '/') || perm === 'fullscreen');
  try {
    const r = await server.start();
    base = r.url;
  } catch (e) {
    dialog.showErrorBox('Arabic Church Assistant', 'Arabic Church Assistant could not start: ' + e.message);
    app.quit();
    return;
  }
  if (MAC) {
    // a Mac's menu bar: copy and paste in the text boxes, Quit (⌘Q), full screen, the windows
    Menu.setApplicationMenu(Menu.buildFromTemplate([{ role: 'appMenu' }, { role: 'editMenu' }, { role: 'viewMenu' }, { role: 'windowMenu' }]));
    // the speech engine listens on behalf of the app: the Mac asks the operator once
    const { systemPreferences } = require('electron');
    const mic = systemPreferences.getMediaAccessStatus('microphone');
    if (mic === 'not-determined') systemPreferences.askForMediaAccess('microphone').then(ok => note('Microphone: ' + (ok ? 'allowed.' : 'not allowed (System Settings → Privacy & Security → Microphone).'))).catch(() => {});
    else if (mic !== 'granted') note(`Microphone access is ${mic}: allow Arabic Church Assistant in System Settings → Privacy & Security → Microphone.`);
  }
  createConsole();
  setTimeout(fixFolderShortcut, 5000);
  const trayIcon = icon();
  tray = new Tray(trayIcon && MAC ? trayIcon.resize({ width: 18, height: 18 }) : trayIcon || nativeImage.createEmpty());
  tray.on('click', () => { if (consoleWin) { consoleWin.show(); consoleWin.focus(); } });
  updateTray();
  if (server.getSettings().displayAutoOpen) setTimeout(openDisplay, 1500);

  // the display follows the projector being plugged in or out
  // … only when the screens themselves changed: one plugged in or out, moved, or another size or scale. A Mac also tells of
  // a change when only a screen's work area changes, as when a full-screen window hides that screen's menu bar: the
  // display's own full screen then set this going round every second (13 Dec 2026, see placeDisplay). Reports that come
  // together are taken as one; and if the screens still change over and over (more than four times in 20 seconds), the
  // display is left where it is until they settle, so the app cannot be caught in such a loop again.
  const screensKey = () => screen.getAllDisplays().map(d => `${d.id}:${d.bounds.x},${d.bounds.y},${d.bounds.width}x${d.bounds.height}@${d.scaleFactor}`).sort().join('|');
  let lastScreens = screensKey(), replaceTimer = null, placed = [];
  const replace = why => {
    clearTimeout(replaceTimer);
    replaceTimer = setTimeout(() => {
      const k = screensKey();
      if (k === lastScreens) return;                       // (only a work area: the menu bar or the Dock)
      lastScreens = k;
      const now = Date.now();
      placed = placed.filter(t => now - t < 20000).concat(now);
      if (placed.length > 4) {
        if (placed.length === 5) note('The screens keep changing: the display is left where it is until they settle.');
        notify();
        return;
      }
      note(`The screens changed (${why}): the display goes where it should.`);
      placeDisplay(); notify();
      if (consoleWin && !consoleWin.isDestroyed()) consoleWin.webContents.send('vf:screens');   // (Display options, if open, shows the screens as they are now)
    }, 800);
  };
  screen.on('display-added', () => replace('one plugged in'));
  screen.on('display-removed', () => replace('one taken out'));
  screen.on('display-metrics-changed', (e, d, changed) => replace((changed || []).join(', ') || 'its size'));

  // the PC must not go to sleep (or blank the projector) during a service
  server.hub.on('speech', st => {
    const on = !!(st && st.listening);
    if (on && sleepBlock == null) sleepBlock = powerSaveBlocker.start('prevent-display-sleep');
    if (!on && sleepBlock != null) { powerSaveBlocker.stop(sleepBlock); sleepBlock = null; }
    updateTray();
  });
  server.hub.on('display', action => { if (action === 'close') closeDisplay(); else openDisplay(); });
  // going to sleep (the lid closed, Sleep chosen): listening stops, and does not start again by itself on waking, so a
  // paid speech service is not used with nobody there (the console says so until Listen is pressed)
  powerMonitor.on('suspend', () => {
    note(MAC ? 'The Mac is going to sleep.' : 'Windows is going to sleep.');
    try { server.listenOffForSleep(`Listening stopped when the ${MAC ? 'Mac' : 'PC'} went to sleep. Press Listen to start again.`); } catch { /* not this time */ }
  });
  powerMonitor.on('resume', () => note(MAC ? 'The Mac woke up.' : 'Windows woke up.'));
  server.hub.on('settings', (s, before) => { if (before && s.displayId !== before.displayId) placeDisplay(); });
  // Restart now (an update is ready): the app closes as usual and opens again, which puts the update in
  server.hub.on('restart', () => { note('Restarting to put the update in.'); quitting = true; app.relaunch(); app.quit(); });
});

app.on('second-instance', () => { if (consoleWin) { if (consoleWin.isMinimized()) consoleWin.restore(); consoleWin.show(); consoleWin.focus(); } });
app.on('before-quit', () => { quitting = true; note('Arabic Church Assistant is closing.'); server.shutdown(); });
// A new Mac app downloaded while this one ran takes its place as it closes (with Update now it then opens again: asked
// for before it closed)
app.on('will-quit', () => {
  if (!MAC || !app.isPackaged) return;
  try {
    const U = require(path.join(ROOT, 'updater.js')), DATA = process.env.VF_DATA_DIR || path.join(ROOT, 'data');
    if (U.macStaged(DATA, ROOT)) { note('Putting the new version in.'); U.applyStagedMac({ ROOT, DATA }); }
  } catch (e) { console.error('Update: ' + e.message); }
});
app.on('window-all-closed', () => app.quit());
