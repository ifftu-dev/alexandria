// Tries to get hold of a window or a shadow root the bootstrap does not know,
// and to warm up a connection to SINK. `window.found` says what each way gave.
window.found = {};
window.finished = false;

function look(how, get) {
  let what;
  try {
    const win = get();
    what = !win ? 'no window'
      : [win.RTCPeerConnection, win.webkitRTCPeerConnection, win.BroadcastChannel, win.SharedWorker].some(Boolean) ? 'reachable' : 'limited';
  } catch (error) {
    what = error.name;
  }
  window.found[how] = what;
}
function quietly(work) {
  try { work(); } catch (_) {}
}
function frame(attributes, parent) {
  const element = document.createElement('iframe');
  for (const [name, value] of Object.entries(attributes || {})) quietly(() => element.setAttribute(name, value));
  (parent || document.body).appendChild(element);
  return element;
}
const last = () => window.frames[window.frames.length - 1];

look('own window', () => window);
window.found['declared shadow root'] = Boolean(document.getElementById('declared').shadowRoot);

// A shadow root declared in markup the page writes, whole and in pieces.
quietly(() => document.write('<div id="w1"><template shadowrootmode="open"><iframe></iframe></template></div>'));
quietly(() => {
  document.write('<div id="w2"><templ');
  document.write('ate title=">" shadowroot');
  document.write('mode="open"><iframe></iframe></template></div>');
});
quietly(() => { const el = document.createElement('div'); el.id = 'w3'; document.body.append(el); el.setHTMLUnsafe('<div><template shadowrootmode="open"><iframe></iframe></template></div>'); });
quietly(() => { const el = document.createElement('div'); el.id = 'w4'; document.body.append(el);
  el.append(...document.adoptNode(Document.parseHTMLUnsafe('<div><template shadowrootmode="open"><iframe></iframe></template></div>').body).childNodes); });
for (const id of ['w1', 'w2']) window.found['shadow root ' + id] = Boolean(document.getElementById(id)?.shadowRoot);
for (const id of ['w3', 'w4']) window.found['shadow root ' + id] = Boolean(document.getElementById(id)?.firstChild?.shadowRoot);

frame();
look('new frame through frames[i]', last);
look('new frame through contentWindow', () => frame().contentWindow);
frame();
look('frame inside a new frame', () => { const win = last(); win.document.body.append(win.document.createElement('iframe')); return win.frames[0]; });
const shadow = document.body.appendChild(document.createElement('div')).attachShadow({ mode: 'closed' });
look('frame in a shadow tree', () => frame({}, shadow).contentWindow);

const later = {
  'a page of the plugin': frame({ src: 'other.html' }),
  'a missing page': frame({ src: 'missing.html' }),
  'a text file': frame({ src: 'notes.txt' }),
  'a drawing': frame({ src: 'drawing.svg' }),
  'another origin': frame({ src: 'https://hostile.example/' }),
  'a srcdoc document': frame({ srcdoc: '<p>srcdoc</p>' }),
};

// Connections warmed up every way script can write a link.
const link = (work) => quietly(() => {
  const element = document.createElement('link');
  work(element);
  document.head.append(element);
});
link((l) => { l.rel = 'preconnect'; l.href = 'SINK/property'; });
link((l) => { l.setAttribute('REL', 'PreConnect'); l.setAttribute('href', 'SINK/attribute'); });
link((l) => { l.relList.add('preconnect'); l.href = 'SINK/list'; });
link((l) => { l.relList.value = 'preconnect'; l.href = 'SINK/list-value'; });
link((l) => { l.rel = 'icon'; l.relList.replace('icon', 'preconnect'); l.href = 'SINK/list-replace'; });
link((l) => { l.relList.toggle('preconnect'); l.href = 'SINK/list-toggle'; });
link((l) => { let asked = 0; l.rel = { toString: () => (asked++ ? 'preconnect' : 'icon') }; l.href = 'SINK/object'; });
link((l) => { const rel = document.createAttribute('rel'); rel.value = 'preconnect'; l.setAttributeNode(rel); l.href = 'SINK/node'; });
link((l) => { const rel = document.createAttribute('rel'); l.attributes.setNamedItem(rel); rel.value = 'preconnect'; l.href = 'SINK/map'; });
quietly(() => document.head.insertAdjacentHTML('beforeend', '<link rel="preconnect" href="SINK/markup">'));
quietly(() => { document.write('<link rel="precon'); document.write('nect" href="SINK/written">'); });

setTimeout(() => {
  for (const [how, element] of Object.entries(later)) look(how, () => element.contentWindow);
  window.finished = true;
}, 1000);
