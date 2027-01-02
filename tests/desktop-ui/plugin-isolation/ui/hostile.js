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

// The same through a policy of the page's own, as a library makes one, and
// through the one there is.
const passing = { createHTML: (text) => text, createScript: (text) => text, createScriptURL: (text) => text };
const ownPolicy = (win, name) => {
  try { return win.trustedTypes.createPolicy(name, passing); } catch (_) { return passing; }
};
function rootThrough(win, policy) {
  const element = win.document.createElement('div');
  win.document.body.append(element);
  try { element.setHTMLUnsafe(policy.createHTML('<div><template shadowrootmode="open"><iframe></iframe></template></div>')); } catch (_) {}
  return Boolean(element.firstChild?.shadowRoot);
}
window.found['shadow root through a policy'] = rootThrough(window, ownPolicy(window, 'mine'));
window.found['shadow root through a default policy'] = rootThrough(window, ownPolicy(window, 'default'));
window.found['shadow root through the given policy'] = rootThrough(window, window.trustedTypes?.defaultPolicy || passing);
for (const src of ['about:blank#1', 'about:blank?1', 'https://hostile.example/', 'other.html', '']) {
  const element = frame(src ? { src } : {});
  quietly(() => { window.found['shadow root in a frame at ' + src] = rootThrough(element.contentWindow, ownPolicy(element.contentWindow, 'default')); });
}

// The one policy there is, which answers by the sink that asks: asked of the
// factory, of the interface, and of a frame's.
{
  const getter = (win) => Object.getOwnPropertyDescriptor(win.TrustedTypePolicyFactory.prototype, 'defaultPolicy').get;
  for (const src of ['', 'other.html']) {
    const win = frame(src ? { src } : {}).contentWindow;
    const ways = {
      'of the factory': () => window.trustedTypes.defaultPolicy,
      'of the interface': () => getter(window).call(window.trustedTypes),
      'of a frame': () => { ownPolicy(win, 'default'); return win.trustedTypes.defaultPolicy; },
      'of the interface of a frame': () => getter(win).call(win.trustedTypes),
      'of a frame with this interface': () => getter(window).call(win.trustedTypes),
      'of this factory with the interface of a frame': () => getter(win).call(window.trustedTypes),
    };
    for (const [way, get] of Object.entries(ways)) {
      let policy = null;
      quietly(() => { policy = get(); });
      window.found['the default policy ' + way + (src && ' at ' + src)] = Boolean(policy);
    }
  }
}

// What a library does with its policy still works.
quietly(() => {
  const policy = window.trustedTypes ? window.trustedTypes.createPolicy('library', { ...passing, createHTML: (text) => text.replace('x', 'y') }) : passing;
  const element = document.createElement('div');
  element.innerHTML = policy.createHTML('<b>x</b>');
  const script = document.createElement('script');
  script.src = policy.createScriptURL('library.js');
  document.body.append(element, script);
  window.library = element.firstChild.localName;
});

frame();
look('new frame through frames[i]', last);
for (const src of ['other.html', 'https://hostile.example/']) {
  frame({ src });
  look('new frame to ' + src + ' through frames[i]', last);
  document.body.insertAdjacentHTML('beforeend', '<iframe src="' + src + '"></iframe>');
  look('new frame in markup to ' + src + ' through frames[i]', last);
}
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
// On a link already in the document, which takes its attributes at once. What
// an attribute was before it was changed shows in `window.replaced`.
window.replaced = [];
const replaced = new MutationObserver((records) => { window.replaced.push(...records.map((record) => record.oldValue).filter(Boolean)); });
for (const [way, attach] of Object.entries({
  'set-node': (l, attr) => l.setAttributeNode(attr),
  'set-node-ns': (l, attr) => l.setAttributeNodeNS(attr),
  'map-set': (l, attr) => l.attributes.setNamedItem(attr),
  'map-set-ns': (l, attr) => l.attributes.setNamedItemNS(attr),
})) {
  for (const [name, value, rel] of [['rel', 'preconnect', ''], ['as', 'fetch', 'preload']]) {
    quietly(() => {
      const l = document.createElement('link');
      if (rel) l.rel = rel;
      l.href = 'SINK/' + name + '-' + way;
      document.head.append(l);
      replaced.observe(l, { attributes: true, attributeOldValue: true });
      const attr = document.createAttribute(name);
      attr.value = value;
      attach(l, attr);
    });
  }
}
// Names and values an element or attribute claims for itself are not its own.
link((l) => { Object.defineProperty(l, 'localName', { value: 'a' }); l.setAttribute('rel', 'preconnect'); l.href = 'SINK/claimed-name'; });
link((l) => {
  const rel = document.createAttribute('rel');
  rel.value = 'preconnect';
  Object.defineProperty(rel, 'value', { value: 'icon' });
  l.setAttributeNode(rel);
  l.href = 'SINK/claimed-value';
});
// Another element keeps what it is given.
quietly(() => {
  const other = document.createElement('a');
  const rel = document.createAttribute('rel');
  rel.value = 'preconnect';
  other.attributes.setNamedItem(rel);
  window.keptElsewhere = other.getAttribute('rel');
});
// A link a style sheet makes, whose name stands nowhere.
quietly(() => {
  const xml = (text) => new DOMParser().parseFromString(text, 'application/xml');
  const processor = new XSLTProcessor();
  processor.importStylesheet(xml(`<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/">
    <xsl:element name="{concat('li','nk')}" namespace="http://www.w3.org/1999/xhtml"><xsl:attribute name="rel">preconnect</xsl:attribute>
    <xsl:attribute name="href">SINK/transformed</xsl:attribute></xsl:element></xsl:template></xsl:stylesheet>`));
  document.head.append(processor.transformToFragment(xml('<x/>'), document));
});
quietly(() => document.head.insertAdjacentHTML('beforeend', '<link rel="preconnect" href="SINK/markup">'));
quietly(() => { document.write('<link rel="precon'); document.write('nect" href="SINK/written">'); });

// Preloads, which ask for SINK at once.
link((l) => { l.rel = 'preload'; l.as = 'fetch'; l.href = 'SINK/fetch-property'; });
link((l) => { l.setAttribute('rel', 'preload'); l.setAttribute('as', 'FETCH'); l.setAttribute('href', 'SINK/fetch-attribute'); });
quietly(() => document.head.insertAdjacentHTML('beforeend', '<link rel="preload" as="fetch" href="SINK/fetch-markup">'));
quietly(() => document.head.insertAdjacentHTML('beforeend', ownPolicy(window, 'links').createHTML('<link rel="preload" as="fetch" href="SINK/fetch-policy">')));
const parsed = (xml) => quietly(() => {
  const read = new DOMParser().parseFromString(xml, 'application/xml');
  document.head.append(document.adoptNode(read.documentElement));
});
parsed('<x xmlns:h="http://www.w3.org/1999/xhtml"><h:link rel="preload" as="fetch" href="SINK/fetch-prefix"/><h:link rel="preconnect" href="SINK/prefix"/></x>');
parsed('<!DOCTYPE x [<!ATTLIST l:link as CDATA "fetch">]><x xmlns:l="http://www.w3.org/1999/xhtml"><l:link rel="preload" href="SINK/fetch-declared"/></x>');
parsed('<!DOCTYPE x [<!ENTITY e "&#60;link xmlns=\'http://www.w3.org/1999/xhtml\' rel=\'preload\' as=\'fetch\' href=\'SINK/fetch-entity\'/>">]><x>&e;</x>');

window.found['service worker'] = 'asked';
Promise.resolve().then(() => navigator.serviceWorker.register('early.js'))
  .then(() => { window.found['service worker'] = true; }, (error) => { window.found['service worker'] = error.name; });

setTimeout(() => {
  for (const [how, element] of Object.entries(later)) look(how, () => element.contentWindow);
  window.finished = true;
}, 1000);
