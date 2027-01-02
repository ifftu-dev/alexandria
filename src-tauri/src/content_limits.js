// Limits every plugin and package page runs under, shared by both bootstraps
// (`plugins/bootstrap.js`, `package_serving/bootstrap.js`). It is never served
// alone: `untrusted_page.rs` joins it to `network_interfaces.js` and the code
// that uses it inside one function, so nothing here is a global.
//
// What it holds to is what the response headers cannot say:
//
// - peer connections, cross-document channels and service worker registration
//   are removed, and so is `XSLTProcessor`, whose output no rule here reads;
// - a `<link>` never warms up a connection (`preconnect`, `dns-prefetch`) or
//   preloads with `as=fetch`, whichever way it got into the document;
// - declarative shadow roots stay inert templates, so every shadow root comes
//   from `attachShadow`, which is watched;
// - a window content makes without loading a served page (`about:blank`, a
//   `srcdoc` document, a document made from a javascript: address) has the
//   browser's interfaces back, so:
//   - a new frame is limited the moment it exists, from its synchronous
//     `load` event or, when it has an address to go to, as the call that
//     inserted it returns;
//   - a `srcdoc` document is given the page's bootstrap as its first element,
//     or is left empty where the page has none to give;
//   - a javascript: address still runs, but its result never replaces the
//     document. Pages are served with `require-trusted-types-for 'script'`
//     and the default policy turns such an address into one that runs the
//     same code and discards the result. Every other script sink passes
//     through unchanged, so legacy content keeps working. The pages' policy
//     admits no other Trusted Types policy; a library that makes its own gets
//     an object that runs its rules and returns strings, which the default
//     policy then reads like any other. Engines without Trusted Types have
//     their markup sinks wrapped instead.
//
// The handlers apply the same markup rules to what they serve
// (`untrusted_page::inert_markup`).

var PREFIX = 'data-alexandria-';

// ── Markup ──────────────────────────────────────────────────────────────

var SPACE = /[\t\n\f\r ]/;

function isFetch(value) {
  return value.trim().toLowerCase() === 'fetch';
}
function isConnectionHint(token) {
  return /^(preconnect|dns-prefetch)$/i.test(token);
}

// Whether an attribute, as written in markup, is left out. A character
// reference in `as` or `rel` is never needed, so it is not read.
function isRefused(tag, name, value) {
  if (tag === 'template') return name === 'shadowrootmode';
  if (name === 'as') return isFetch(value) || value.indexOf('&') >= 0;
  if (name === 'rel') return value.split(/[\t\n\f\r ]+/).some(isConnectionHint) || value.indexOf('&') >= 0;
  return false;
}

// Where the refused attributes of the tag whose attributes start at `i` are,
// added to `found`. False when the text ends before the tag does.
function readTag(text, i, tag, found) {
  for (;;) {
    while (i < text.length && (SPACE.test(text[i]) || text[i] === '/')) i++;
    if (i >= text.length) return false;
    if (text[i] === '>') return true;
    var start = i++;
    while (i < text.length && !SPACE.test(text[i]) && !/[\/>=]/.test(text[i])) i++;
    var name = text.slice(start, i).toLowerCase();
    while (i < text.length && SPACE.test(text[i])) i++;
    var value = '';
    if (text[i] === '=') {
      i++;
      while (i < text.length && SPACE.test(text[i])) i++;
      var quote = text[i];
      var from = i;
      if (quote === '"' || quote === "'") {
        from++;
        i = text.indexOf(quote, from);
        if (i < 0) return false;
        value = text.slice(from, i++);
      } else {
        while (i < text.length && !SPACE.test(text[i]) && text[i] !== '>') i++;
        value = text.slice(from, i);
      }
    }
    if (isRefused(tag, name, value)) found.push(start);
  }
}

// `text` with every refused attribute renamed, and where an unfinished
// `<link>` or `<template>` tag starts (-1 when there is none). Every `<link`
// and `<template` is read as a tag of its own, wherever it stands, so what
// surrounds one cannot hide it. In XML a name may have a namespace prefix.
function readMarkup(text) {
  var starts = /<(?:[^\t\n\f\r \/>:<]*:)?(link|template)(?=[\t\n\f\r \/>])/gi;
  var found = [];
  var unfinished = -1;
  var match;
  while ((match = starts.exec(text))) {
    if (!readTag(text, match.index + match[0].length, match[1].toLowerCase(), found) && unfinished < 0) {
      unfinished = match.index;
    }
  }
  var markup = '';
  var copied = 0;
  found.sort(function (a, b) { return a - b; }).forEach(function (at, index) {
    if (at === found[index - 1]) return;
    markup += text.slice(copied, at) + PREFIX;
    copied = at;
  });
  markup = (markup + text.slice(copied)).replace(DECLARATIONS, '<!' + PREFIX);
  return { markup: markup, unfinished: unfinished };
}

// A document type's declarations that could hold markup or attributes the
// rules above do not see: default attributes, and an entity written with a
// character reference or a parameter entity. HTML has no such declarations.
var DECLARATIONS = /<!(?=ATTLIST|ENTITY[^"']*(?:%|"[^"]*(?:%|&#)|'[^']*(?:%|&#)))/g;

// The same for `document.write`, which may be given a tag in pieces: the
// start of an unfinished tag waits for the write that goes on with it.
function markupWriter() {
  var held = '';
  return function (input) {
    var text = held + input;
    var from = readMarkup(text).unfinished;
    var tail = /<([a-z]*)$/i.exec(text);
    if (from < 0 && tail && ['link', 'template'].some(function (name) { return name.indexOf(tail[1].toLowerCase()) === 0; })) {
      from = tail.index;
    }
    if (from < 0) from = text.length;
    held = text.slice(from);
    return readMarkup(text.slice(0, from)).markup;
  };
}

// ── One document ────────────────────────────────────────────────────────

// What is wrapped stays writable, so a library can patch it further: the
// engine's own function is not there to be found again.
function wrapSetter(proto, name, change, after) {
  try {
    var descriptor = Object.getOwnPropertyDescriptor(proto, name);
    if (!descriptor || !descriptor.set) return;
    var set = descriptor.set;
    Object.defineProperty(proto, name, {
      get: descriptor.get,
      set: function (value) {
        set.call(this, change ? change(this, value) : value);
        if (after) after(this);
      },
      enumerable: descriptor.enumerable,
      configurable: true,
    });
  } catch (_) {}
}

function wrapMethod(proto, name, wrap) {
  try {
    var original = proto && proto[name];
    if (typeof original !== 'function') return;
    Object.defineProperty(proto, name, { value: wrap(original), writable: true, enumerable: true, configurable: true });
  } catch (_) {}
}

// Reads what the browser itself has under `name`, whatever the object says of
// itself; undefined for an object of another kind.
function reader(proto, name) {
  var descriptor = proto && Object.getOwnPropertyDescriptor(proto, name);
  return function (object) {
    try {
      return descriptor.get.call(object);
    } catch (_) {
      return undefined;
    }
  };
}

// The value a `<link>`'s attribute may have. The value is read once, as the
// text the browser would store.
function linkValue(name, value) {
  if (name === 'as') {
    var as = String(value);
    return isFetch(as) ? '' : as;
  }
  if (name === 'rel') {
    var tokens = String(value).split(/[\t\n\f\r ]+/);
    return tokens.filter(function (token) { return !isConnectionHint(token); }).join(' ');
  }
  return value;
}

// Every way script sets a `<link>`'s `as` and `rel`.
function limitLinks(win) {
  var elementProto = win.Element && win.Element.prototype;
  var attrProto = win.Attr && win.Attr.prototype;
  var mapProto = win.NamedNodeMap && win.NamedNodeMap.prototype;
  var elementName = reader(elementProto, 'localName');
  var attrName = reader(attrProto, 'localName');
  var attrValue = reader(attrProto, 'value');
  var ownerOf = reader(attrProto, 'ownerElement');
  var setAttrValue = attrProto && Object.getOwnPropertyDescriptor(attrProto, 'value').set;
  var isLink = function (element) {
    return String(elementName(element)).toLowerCase() === 'link';
  };
  var clean = function (element, name, value) {
    return isLink(element) ? linkValue(name.toLowerCase(), value) : value;
  };
  if (win.HTMLLinkElement) {
    ['as', 'rel'].forEach(function (name) {
      wrapSetter(win.HTMLLinkElement.prototype, name, function (_link, value) {
        return linkValue(name, value);
      });
    });
  }
  // `relList`. No other token list has a use for these two tokens.
  var listProto = win.DOMTokenList && win.DOMTokenList.prototype;
  wrapSetter(listProto, 'value', function (_list, value) { return linkValue('rel', value); });
  wrapMethod(listProto, 'add', function (original) {
    return function () {
      var tokens = Array.prototype.map.call(arguments, String).filter(function (token) { return !isConnectionHint(token); });
      return original.apply(this, tokens);
    };
  });
  wrapMethod(listProto, 'toggle', function (original) {
    return function (token, force) {
      var name = String(token);
      if (isConnectionHint(name)) return false;
      return arguments.length > 1 ? original.call(this, name, force) : original.call(this, name);
    };
  });
  wrapMethod(listProto, 'replace', function (original) {
    return function (token, replacement) {
      var name = String(replacement);
      return isConnectionHint(name) ? false : original.call(this, token, name);
    };
  });

  wrapMethod(elementProto, 'setAttribute', function (original) {
    return function (attribute, value) {
      var name = String(attribute);
      return original.call(this, name, clean(this, name, value));
    };
  });
  wrapMethod(elementProto, 'setAttributeNS', function (original) {
    return function (namespace, attribute, value) {
      var name = String(attribute);
      return original.call(this, namespace, name, clean(this, name.split(':').pop(), value));
    };
  });
  ['value', 'nodeValue', 'textContent'].forEach(function (name) {
    wrapSetter(name === 'value' ? attrProto : win.Node && win.Node.prototype, name, function (node, value) {
      var attribute = attrName(node);
      return attribute === undefined ? value : clean(ownerOf(node), attribute, value);
    });
  });
  // An attribute made on its own is cleaned before an element has it. Which
  // element that will be is known only afterwards: one that is no link gets
  // the value back.
  [[elementProto, 'setAttributeNode'], [elementProto, 'setAttributeNodeNS'],
    [mapProto, 'setNamedItem'], [mapProto, 'setNamedItemNS']].forEach(function (sink) {
    wrapMethod(sink[0], sink[1], function (original) {
      return function (attr) {
        var name = attrName(attr);
        var given = attrValue(attr);
        var kept = name === undefined ? given : linkValue(name.toLowerCase(), given);
        if (kept === given) return original.apply(this, arguments);
        setAttrValue.call(attr, kept);
        try {
          return original.apply(this, arguments);
        } finally {
          if (!isLink(ownerOf(attr))) setAttrValue.call(attr, given);
        }
      };
    });
  });
}

// Registration always fails; the handlers refuse the script as well.
function refuseServiceWorkers(win) {
  wrapMethod(win.ServiceWorkerContainer && win.ServiceWorkerContainer.prototype, 'register', function () {
    return function () {
      return Promise.reject(new DOMException('Service workers are not available here', 'NotAllowedError'));
    };
  });
}

// What `createPolicy` gives: the caller's own rules, returning strings.
function stringPolicy(name, rules) {
  var policy = { name: String(name) };
  ['createHTML', 'createScript', 'createScriptURL'].forEach(function (method) {
    policy[method] = function (input) {
      var rule = rules && rules[method];
      if (typeof rule !== 'function') throw new TypeError('Policy ' + policy.name + ' has no ' + method);
      var args = Array.prototype.slice.call(arguments);
      args[0] = String(input);
      var made = rule.apply(undefined, args);
      return made === null || made === undefined ? '' : String(made);
    };
  });
  return Object.freeze(policy);
}

// The markup sinks of an engine without Trusted Types. `read` is given the
// markup, `write` what `document.write` gets, `frame` a `srcdoc` document.
function wrapMarkupSinks(win, read, write, frame) {
  var proto = function (name) { return win[name] && win[name].prototype; };
  var nullable = function (_node, value) { return value === null ? '' : read(String(value)); };
  [['Element', 'innerHTML'], ['Element', 'outerHTML'], ['ShadowRoot', 'innerHTML']].forEach(function (sink) {
    if (proto(sink[0])) wrapSetter(proto(sink[0]), sink[1], nullable);
  });
  if (proto('HTMLIFrameElement')) {
    wrapSetter(proto('HTMLIFrameElement'), 'srcdoc', function (_node, value) { return frame(String(value)); });
  }
  [
    [proto('Element'), 'insertAdjacentHTML', 1],
    [proto('Element'), 'setHTMLUnsafe', 0],
    [proto('ShadowRoot'), 'setHTMLUnsafe', 0],
    [win.Document, 'parseHTMLUnsafe', 0],
    [proto('Range'), 'createContextualFragment', 0],
    [proto('DOMParser'), 'parseFromString', 0],
    [proto('Document'), 'execCommand', 2],
  ].forEach(function (sink) {
    wrapMethod(sink[0], sink[1], function (original) {
      return function () {
        var args = Array.prototype.slice.call(arguments);
        // None given is not a text: the browser knows what to make of it.
        var given = args[sink[2]];
        if (given !== undefined && given !== null) args[sink[2]] = read(String(given));
        return original.apply(this, args);
      };
    });
  });
  var docProto = proto('Document');
  var writeMarkup = docProto && docProto.write;
  [['write', ''], ['writeln', '\n']].forEach(function (sink) {
    wrapMethod(docProto, sink[0], function () {
      return function () {
        return writeMarkup.call(this, write(Array.prototype.join.call(arguments, '') + sink[1]));
      };
    });
  });
}

function isFrame(node) {
  return Boolean(node) && (node.tagName === 'IFRAME' || node.tagName === 'FRAME');
}

/**
 * Limits `win` and every window its content makes. `bootstrapTag` is the
 * markup that loads the page's bootstrap, given to `srcdoc` documents; when
 * it is empty they stay empty. `also` does the page kind's own work in each
 * of those windows.
 */
function limitContent(win, bootstrapTag, also) {
  var Address = win.URL;
  var here = win.location;

  // Whether a frame is on its way to a page that brings its own bootstrap.
  // Its first blank window is then kept for that page: a default policy made
  // now would be left behind in WebKit and the page could not make its own.
  // Only such a page is waited for. Any other address, and every frame where
  // there is no bootstrap to give, may leave the blank document in place.
  function leaving(element) {
    if (!bootstrapTag) return false;
    try {
      if (element.getAttribute('srcdoc') !== null) return true;
      var src = element.getAttribute('src');
      if (!src) return false;
      var to = new Address(src, element.baseURI);
      return to.protocol === here.protocol && to.host === here.host;
    } catch (_) {
      return false;
    }
  }

  function withBootstrap(markup) {
    if (!bootstrapTag) return '';
    return markup.indexOf(bootstrapTag) === 0 ? markup : bootstrapTag + markup;
  }

  // The default Trusted Types policy (see the header). Without it a page
  // served with the Trusted Types requirement could not use any string sink.
  function defaultRules() {
    var write = markupWriter();
    return {
      createHTML: function (input, _type, sink) {
        if (/^Document write/.test(sink)) return write(String(input));
        var markup = readMarkup(String(input)).markup;
        return sink === 'HTMLIFrameElement srcdoc' ? withBootstrap(markup) : markup;
      },
      createScript: function (input, _type, sink) {
        if (sink !== 'Location href') return input;
        return 'void eval(' + JSON.stringify(String(input)) + ')';
      },
      createScriptURL: function (input) {
        return input;
      },
    };
  }

  // Makes the default policy the only one there is. With `wait` it is made
  // when first asked for: the page the window is kept for asks, and whoever
  // asks gets these rules.
  function trustedTypes(target, wait) {
    var factory = target.trustedTypes;
    if (!factory) {
      wrapMarkupSinks(target, function (markup) { return readMarkup(markup).markup; }, markupWriter(), function (markup) {
        return withBootstrap(readMarkup(markup).markup);
      });
      return;
    }
    var create = factory.createPolicy;
    var made = false;
    function makeDefault() {
      if (made) return;
      made = true;
      try {
        create.call(factory, 'default', defaultRules());
      } catch (_) {}
    }
    // Its rules are for the browser to call, which says which sink asks. The
    // interface gives it for any window's factory, so none keeps the getter,
    // a window that waits included.
    try {
      Object.defineProperty(Object.getPrototypeOf(factory), 'defaultPolicy', {
        get: function () { return null; },
        enumerable: true,
        configurable: false,
      });
    } catch (_) {}
    if (!wait) makeDefault();
    var limited = function () {
      return function (name, rules) {
        if (String(name) === 'default') makeDefault();
        return stringPolicy(name, rules);
      };
    };
    wrapMethod(Object.getPrototypeOf(factory), 'createPolicy', limited);
    wrapMethod(factory, 'createPolicy', limited);
  }

  // A frame content added or changed: its window is limited, a `srcdoc`
  // document gets the bootstrap, a javascript: address becomes a blank page.
  // Once `loaded`, what it shows is there to stay, a PDF for one.
  function guardFrame(element, loaded) {
    try {
      var srcdoc = element.getAttribute('srcdoc');
      if (srcdoc !== null) {
        var limited = withBootstrap(readMarkup(srcdoc).markup);
        if (limited !== srcdoc) element.setAttribute('srcdoc', limited);
      }
      var src = element.getAttribute('src');
      // As the browser reads it, which passes over control characters and line
      // breaks. Such an address is a whole one: it needs no base.
      if (src && new Address(src).protocol === 'javascript:') element.setAttribute('src', 'about:blank');
    } catch (_) {}
    limitFrame(element, element.contentWindow, loaded);
  }

  function limitFrame(element, target, loaded) {
    try {
      limit(target, !loaded && leaving(element));
    } catch (_) {}
  }

  // Watches `root` (a document or shadow root) for frames: synchronously
  // through their `load` event, which a new frame fires as it is inserted,
  // and through a mutation observer for markup the parser or script adds,
  // which runs before any `srcdoc` document can load.
  function watch(target, root) {
    try {
      root.addEventListener('load', function (event) {
        if (isFrame(event.target)) guardFrame(event.target, true);
      }, true);
    } catch (_) {}
    try {
      new target.MutationObserver(function (records) {
        records.forEach(function (record) {
          if (record.type === 'attributes') {
            if (isFrame(record.target)) guardFrame(record.target);
            return;
          }
          record.addedNodes.forEach(function (node) {
            if (node.nodeType !== 1) return;
            if (isFrame(node)) guardFrame(node);
            if (!node.firstElementChild) return;
            Array.prototype.forEach.call(node.querySelectorAll('iframe, frame'), function (frame) { guardFrame(frame); });
          });
        });
      }).observe(root, { childList: true, subtree: true, attributes: true, attributeFilter: ['srcdoc', 'src'] });
    } catch (_) {}
  }

  // Every call that can insert a frame limits the frames there are before it
  // returns, in the document it was made on.
  function limitInsertions(target) {
    var limitFrames = function (node) {
      try {
        var doc = node.startContainer || node;
        var view = (doc.ownerDocument || doc).defaultView;
        for (var i = 0; view && view[i]; i++) limitFrameWindow(view[i]);
      } catch (_) {}
    };
    var inserted = ['append', 'prepend', 'replaceChildren', 'moveBefore'];
    var beside = ['before', 'after', 'replaceWith'];
    [
      ['Node', ['appendChild', 'insertBefore', 'replaceChild']],
      ['Element', inserted.concat(beside, ['insertAdjacentElement', 'insertAdjacentHTML', 'setHTML', 'setHTMLUnsafe'])],
      ['Document', inserted.concat(['write', 'writeln', 'execCommand'])],
      ['DocumentFragment', inserted],
      ['ShadowRoot', ['setHTML', 'setHTMLUnsafe']],
      ['CharacterData', beside],
      ['Range', ['insertNode', 'surroundContents']],
    ].forEach(function (entry) {
      entry[1].forEach(function (name) {
        wrapMethod(target[entry[0]] && target[entry[0]].prototype, name, function (original) {
          return function () {
            try {
              return original.apply(this, arguments);
            } finally {
              limitFrames(this);
            }
          };
        });
      });
    });
    [['Element', 'innerHTML'], ['Element', 'outerHTML'], ['ShadowRoot', 'innerHTML'], ['Document', 'body']].forEach(function (sink) {
      if (target[sink[0]]) wrapSetter(target[sink[0]].prototype, sink[1], null, limitFrames);
    });
  }

  function limitFrameWindow(view) {
    // A frame at another origin has no element to give, and throws.
    try {
      limitFrame(view.frameElement, view);
    } catch (_) {}
  }

  // Once per document, not per window: a frame limited while it still
  // showed its first blank document keeps the same window when it moves on
  // to a page at the same origin, and that page needs its own pass.
  function limit(target, wait) {
    if (!target) return;
    try {
      var doc = target.document;
      if (doc.__alexandriaContentLimited) return;
      Object.defineProperty(doc, '__alexandriaContentLimited', { value: true });
    } catch (_) {
      return;
    }

    try {
      trustedTypes(target, wait);
    } catch (_) {}
    hideNetworkInterfaces(target);
    // What a style sheet makes goes through no markup sink.
    hide(target, 'XSLTProcessor');
    refuseServiceWorkers(target);
    // Markup that arrives in pieces goes through `document.write` only.
    ['Document', 'Element', 'ShadowRoot'].forEach(function (name) {
      var proto = target[name] && target[name].prototype;
      if (!proto) return;
      Object.getOwnPropertyNames(proto).forEach(function (method) {
        if (/^stream.*HTML/.test(method)) hide(proto, method);
      });
    });
    if (also) also(target);
    limitLinks(target);
    limitInsertions(target);

    // Frames in this document and in every shadow tree content attaches.
    watch(target, target.document);
    wrapMethod(target.Element && target.Element.prototype, 'attachShadow', function (original) {
      return function () {
        var root = original.apply(this, arguments);
        watch(target, root);
        return root;
      };
    });

    // A frame the content makes without loading a served page (about:blank,
    // a written document) gets no bootstrap of its own; limit it when the
    // content reaches for its window, too.
    try {
      var frameProto = target.HTMLIFrameElement && target.HTMLIFrameElement.prototype;
      ['contentWindow', 'contentDocument'].forEach(function (name) {
        var descriptor = Object.getOwnPropertyDescriptor(frameProto, name);
        if (!descriptor || !descriptor.get) return;
        var original = descriptor.get;
        Object.defineProperty(frameProto, name, {
          get: function () {
            var value = original.call(this);
            limitFrame(this, name === 'contentWindow' ? value : value && value.defaultView);
            return value;
          },
          configurable: false,
        });
      });
    } catch (_) {}
  }

  limit(win, false);
}
