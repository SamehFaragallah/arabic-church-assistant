// What the pages may ask the desktop app for (window.vfDesktop). In a normal browser it doesn't exist,
// and the pages fall back to browser behaviour.
'use strict';
const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('vfDesktop', {
  displays: () => ipcRenderer.invoke('vf:displays'),
  // Display options (13 Dec 2026): the controls to another screen, Windows' Extend / Duplicate, each screen's number
  consoleTo: id => ipcRenderer.invoke('vf:console-to', id),
  screenMode: mode => ipcRenderer.invoke('vf:screen-mode', mode),
  showScreenNumbers: () => ipcRenderer.invoke('vf:screen-numbers'),
  onScreens: fn => ipcRenderer.on('vf:screens', () => fn()),
  platform: process.platform,
  openDisplay: () => ipcRenderer.invoke('vf:display-open'),
  closeDisplay: () => ipcRenderer.invoke('vf:display-close'),
  displayState: () => ipcRenderer.invoke('vf:display-state'),
  toggleDisplayFullscreen: () => ipcRenderer.invoke('vf:display-fullscreen'),
  pickFile: () => ipcRenderer.invoke('vf:pick-file'),
  openExternal: url => ipcRenderer.invoke('vf:open-external', url),
  openInBrowser: p => ipcRenderer.invoke('vf:open-in-browser', p),      // an app page in the PC's browser (Cast the display, 8 Dec 2026)
  // the console's own "Quit?" (8 Dec 2026): told it is up (else Windows' box comes after 1.5 s), then the answer
  onAskQuit: fn => ipcRenderer.on('vf:ask-quit', (e, d) => { ipcRenderer.send('vf:quit-ack'); fn(d || {}); }),
  quitAnswer: yes => ipcRenderer.send('vf:quit-answer', !!yes),
  openFolder: which => ipcRenderer.invoke('vf:open-folder', which),
  info: () => ipcRenderer.invoke('vf:info'),
  onDisplayState: fn => ipcRenderer.on('display-state', (e, st) => fn(st)),
  showTutorial: () => ipcRenderer.invoke('vf:tutorial'),            // Settings: close, and play the tutorial over the app (7 Dec 2026)
  onTutorial: fn => ipcRenderer.on('vf:tutorial', () => fn()),
});
