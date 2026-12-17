// Language Lab — one element = one activity, chosen by `content.activity`:
// dictation | reading | writing | builder | read_aloud.
//
// Graded activities submit through `alex.submit`; the host runs the
// deterministic language-lab grader and replies with the score. Answer keys
// live in `content.grader_private`, which the host strips before `init`, so
// this script never sees them. Read-aloud recordings go to the instructor
// inbox (`type: 'irl_review'`) and can be checked by the host's on-device
// speech model (`speech_check` event), with inline model download & live
// recording waveform visualization.

import {
  bytesToBase64,
  extForMime,
  floatToPcm16LE,
  glossarySegments,
  pickVoice,
  readSettings,
  tokens,
  wordDiff,
  writingTips,
} from './lang.js';
import { str } from './i18n.js';

const STATE_VERSION = 1;
const MAX_RECORD_MS = 30_000;
const SPEECH_SAMPLE_RATE = 16_000;
const WAVE_BAR_COUNT = 32;
const PLAYBACK_BAR_COUNT = 28;
const QUIET_MIC_THRESHOLD = 0.012;
const QUIET_MIC_DELAY_MS = 2_200;

const root = document.getElementById('app');

let content = {};
let settings = readSettings(null);
let lang = settings.ui_language;
let granted = new Set();
let state = freshState('');
let activeItemIndex = 0;

/** Live, non-persisted recordings: index → { blob, url, mime, peaks, durationSec }. */
const recordings = new Map();
/** Active playback state: { index, audio, playing, progress }. */
let activePlayback = null;
/** Non-persisted UI flags: index → { busy, error, packMissing, unavailable }. */
const itemUi = new Map();
/** Live recording session. */
let activeRecorder = null;
let footerStatus = null;
let submitting = false;

/** On-device speech pack status for the lesson's target language. */
const speechPack = {
  lang: 'en',
  loaded: false,
  pack: null, // { lang, name, native_name, size_bytes, download_bytes, installed }
  metered: false,
  downloading: false,
  downloaded: 0,
  total: 0,
  error: null,
  dismissedPrompt: false,
  pendingCheck: null, // { index, text } — auto-runs check after inline install completes
};

// ------------------------------------------------------------------ helpers

function freshState(activity) {
  return {
    v: STATE_VERSION,
    activity,
    lang: null,
    answers: [],
    selected: [],
    orders: [],
    score: null,
    submitted: false,
    recorded: [],
    sent: [],
    checks: [],
    completed: false,
  };
}

function restoreState(raw, activity) {
  if (!raw || typeof raw !== 'object' || raw.v !== STATE_VERSION || raw.activity !== activity) {
    return freshState(activity);
  }
  const s = { ...freshState(activity), ...raw };
  for (const k of ['answers', 'selected', 'orders', 'recorded', 'sent', 'checks']) {
    if (!Array.isArray(s[k])) s[k] = [];
  }
  return s;
}

let persistTimer = null;
function persist() {
  clearTimeout(persistTimer);
  persistTimer = setTimeout(() => {
    void alex.persistState(state).catch(() => {});
  }, 350);
}

/** Tiny DOM builder: h('div', { class: 'x', onclick: fn }, child, 'text'). */
function h(tag, attrs, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v === null || v === undefined || v === false) continue;
    if (k.startsWith('on') && typeof v === 'function') el.addEventListener(k.slice(2), v);
    else if (k === 'class') el.className = v;
    else if (k === 'value') el.value = String(v);
    else if (k in el && typeof v !== 'string') el[k] = v;
    else el.setAttribute(k, v === true ? '' : String(v));
  }
  for (const c of children.flat()) {
    if (c === null || c === undefined || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
  return el;
}

function svgIcon(pathD, fill = false) {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('class', 'btn-ico');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  if (fill) {
    svg.setAttribute('fill', 'currentColor');
  } else {
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', '2');
    svg.setAttribute('stroke-linecap', 'round');
    svg.setAttribute('stroke-linejoin', 'round');
  }
  const p = document.createElementNS(ns, 'path');
  p.setAttribute('d', pathD);
  svg.appendChild(p);
  return svg;
}

const ICONS = {
  play: () => svgIcon('M8 5v14l11-7z', true),
  pause: () => svgIcon('M6 5h4v14H6zm8 0h4v14h-4z', true),
  stop: () => svgIcon('M6 6h12v12H6z', true),
  mic: () => svgIcon('M12 1a3 3 0 00-3 3v8a3 3 0 006 0V4a3 3 0 00-3-3zM19 10v2a7 7 0 01-14 0v-2M12 19v4M8 23h8'),
  slow: () => svgIcon('M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z'),
  check: () => svgIcon('M5 13l4 4L19 7'),
  send: () => svgIcon('M22 2L11 13M22 2l-7 20-4-9-9-4 20-7z'),
  download: () => svgIcon('M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-4l-4 4m0 0l-4-4m4 4V4'),
  reset: () => svgIcon('M4 4v5h5M20 20v-5h-5M5 9a7 7 0 0112.9-2M19 15a7 7 0 01-12.9 2'),
};

/** Bilingual text node: Hindi first with English beneath, or English only. */
function bi(key, params) {
  if (lang === 'en') return h('span', { lang: 'en' }, str(key, 'en', params));
  return h(
    'span',
    { class: 'bi' },
    h('span', { class: 'pri', lang: 'hi' }, str(key, 'hi', params)),
    h('span', { class: 'sec', lang: 'en' }, str(key, 'en', params)),
  );
}

/** Plain string in the current language (for aria-labels / placeholders). */
function t(key, params) {
  return str(key, lang, params);
}

function errText(e) {
  return String((e && e.message) || e || 'unknown error');
}

function items() {
  return Array.isArray(content.items) ? content.items : [];
}

function targetLangCode() {
  return typeof content.lang === 'string' && content.lang.trim() ? content.lang.trim().toLowerCase() : 'en';
}

function formatBytes(bytes) {
  if (!bytes || bytes <= 0) return '—';
  if (bytes >= 1_000_000_000) return `${(bytes / 1_000_000_000).toFixed(1)} GB`;
  if (bytes >= 1_000_000) return `${(bytes / 1_000_000).toFixed(1)} MB`;
  if (bytes >= 1_000) return `${Math.round(bytes / 1_000)} KB`;
  return `${bytes} B`;
}

function formatSec(sec) {
  const s = Math.max(0, Math.floor(sec));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${m}:${String(rem).padStart(2, '0')}`;
}

function hintEl(text) {
  if (!settings.show_hints || typeof text !== 'string' || !text.trim()) return null;
  return h('div', { class: 'hint', lang: 'hi' }, h('b', {}, t('hint') + ': '), text);
}

function coachTipEl(text) {
  if (!settings.show_hints || typeof text !== 'string' || !text.trim()) return null;
  return h(
    'div',
    { class: 'coach-tip', lang: 'hi' },
    h('span', { class: 'coach-tip-badge' }, t('hint')),
    h('span', {}, text),
  );
}

// --------------------------------------------------------------------- TTS

const tts = {
  supported:
    typeof window.speechSynthesis !== 'undefined' &&
    typeof window.SpeechSynthesisUtterance !== 'undefined',
  voice: null,
  noEnglish: false,
  load() {
    if (!this.supported) return;
    const pick = () => {
      const voices = window.speechSynthesis.getVoices() || [];
      const before = this.noEnglish;
      this.voice = pickVoice(voices);
      this.noEnglish = voices.length > 0 && !this.voice;
      if (before !== this.noEnglish && content.activity) render();
    };
    pick();
    if (typeof window.speechSynthesis.addEventListener === 'function') {
      window.speechSynthesis.addEventListener('voiceschanged', pick);
    } else {
      window.speechSynthesis.onvoiceschanged = pick;
    }
  },
  speak(text, slow) {
    if (!this.supported || !text) return;
    const synth = window.speechSynthesis;
    synth.cancel();
    const u = new SpeechSynthesisUtterance(text);
    const rate = settings.speech_rate * (slow ? 0.65 : 1);
    u.rate = Math.max(0.3, Math.min(2, rate));
    if (this.voice) {
      u.voice = this.voice;
      u.lang = this.voice.lang;
    } else {
      u.lang = 'en-IN';
    }
    synth.speak(u);
  },
  stop() {
    if (this.supported) window.speechSynthesis.cancel();
  },
};

function listenButtons(text, compact = false) {
  const cls = compact ? 'sm' : '';
  return [
    h(
      'button',
      { type: 'button', class: cls, disabled: !tts.supported, onclick: () => tts.speak(text, false) },
      ICONS.play(),
      bi('listen'),
    ),
    h(
      'button',
      { type: 'button', class: cls, disabled: !tts.supported, onclick: () => tts.speak(text, true) },
      ICONS.slow(),
      bi('listen_slow'),
    ),
  ];
}

// --------------------------------------------------------------- rendering

function render() {
  document.documentElement.lang = lang === 'en' ? 'en' : 'hi';
  const activity = content.activity;
  const renderer = RENDERERS[activity];
  root.replaceChildren();
  if (!renderer) {
    root.append(h('div', { class: 'notice bad' }, bi('unknown_activity')));
    return;
  }
  root.append(header(`${activity}_title`, `${activity}_intro`));
  if (!tts.supported) root.append(h('div', { class: 'notice warn' }, bi('tts_unavailable')));
  else if (tts.noEnglish) root.append(h('div', { class: 'notice' }, bi('no_english_voice')));
  renderer();
}

function setUiLang(next) {
  if (lang === next) return;
  lang = next;
  state.lang = lang;
  persist();
  render();
}

function header(titleKey, introKey) {
  const toggle = h(
    'div',
    { class: 'lang-seg', role: 'group', 'aria-label': str('switch_language', lang) },
    h(
      'button',
      {
        type: 'button',
        class: lang === 'en' ? 'is-active' : '',
        'aria-pressed': String(lang === 'en'),
        lang: 'en',
        onclick: () => setUiLang('en'),
      },
      'EN',
    ),
    h(
      'button',
      {
        type: 'button',
        class: lang === 'hi' ? 'is-active' : '',
        'aria-pressed': String(lang === 'hi'),
        lang: 'hi',
        onclick: () => setUiLang('hi'),
      },
      'हिन्दी',
    ),
  );
  return h(
    'div',
    {},
    h('div', { class: 'head' }, h('h1', {}, bi(titleKey)), toggle),
    h('p', { class: 'intro' }, bi(introKey)),
  );
}

/** Submit footer shared by the graded activities. */
function gradedFooter(buildSubmission, hasAnswer) {
  const status = h('span', { class: 'status', role: 'status' });
  const button = h('button', { type: 'button', class: 'primary' }, bi('submit'));
  const footer = h('div', { class: 'footer' }, button, status);

  if (state.submitted) {
    button.replaceChildren(bi('try_again'));
    button.classList.remove('primary');
    button.addEventListener('click', () => {
      state.submitted = false;
      state.score = null;
      footerStatus = null;
      persist();
      render();
    });
    if (typeof state.score === 'number') {
      status.append(
        h('span', { class: 'score-badge' }, bi('score', { pct: Math.round(state.score * 100) })),
      );
    } else {
      status.append(bi('submitted_no_score'));
    }
    return footer;
  }

  if (footerStatus) {
    status.className = `status ${footerStatus.kind === 'error' ? 'error' : ''}`;
    status.append(footerStatus.node);
  }
  button.disabled = submitting;
  button.addEventListener('click', async () => {
    if (submitting) return;
    if (!hasAnswer()) {
      footerStatus = { kind: 'error', node: bi('need_answer') };
      render();
      return;
    }
    submitting = true;
    footerStatus = { kind: 'info', node: bi('submitting') };
    render();
    try {
      const resp = await alex.submit(buildSubmission(), { activity: content.activity });
      submitting = false;
      footerStatus = null;
      onScored(resp && typeof resp.score === 'number' ? resp.score : null);
    } catch (e) {
      submitting = false;
      footerStatus = { kind: 'error', node: bi('submit_failed', { error: errText(e) }) };
      render();
    }
  });
  return footer;
}

function onScored(score) {
  state.submitted = true;
  state.score = score;
  persist();
  void alex.complete(1, typeof score === 'number' ? score : undefined).catch(() => {});
  render();
}

// --------------------------------------------------------------- dictation

function renderDictation() {
  const list = h('div', { class: 'items' });
  items().forEach((item, i) => {
    const text = String(item?.text ?? '');
    const input = h('input', {
      type: 'text',
      value: state.answers[i] ?? '',
      placeholder: t('type_here'),
      autocomplete: 'off',
      autocapitalize: 'off',
      spellcheck: 'false',
      disabled: state.submitted,
      'aria-label': t('item_n', { n: i + 1 }),
      oninput: (e) => {
        state.answers[i] = e.target.value;
        persist();
      },
    });
    const card = h(
      'section',
      { class: 'card' },
      h('div', { class: 'card-label' }, bi('item_n', { n: i + 1 })),
      h('div', { class: 'row' }, ...listenButtons(text, true)),
      h('div', { class: 'field row' }, input),
      hintEl(item?.hint_hi),
    );
    if (state.submitted) {
      const { ops } = wordDiff(tokens(text), tokens(state.answers[i] ?? ''));
      card.append(
        h(
          'div',
          { class: 'words', 'aria-label': t('correct_sentence') },
          ops.map((op) => h('span', { class: `w ${op.status}` }, op.word)),
        ),
        h('div', { class: 'hint' }, h('b', {}, t('correct_sentence') + ': '), h('span', { lang: 'en' }, text)),
      );
    }
    list.append(card);
  });
  root.append(list);
  if (state.submitted) root.append(h('div', { class: 'legend' }, bi('diff_legend')));
  root.append(
    gradedFooter(
      () => ({ answers: items().map((_, i) => String(state.answers[i] ?? '')) }),
      () => items().some((_, i) => String(state.answers[i] ?? '').trim() !== ''),
    ),
  );
}

// ----------------------------------------------------------------- reading

let openGloss = null; // { button, popover }

function closeGloss() {
  if (!openGloss) return;
  openGloss.button.setAttribute('aria-expanded', 'false');
  openGloss.popover.remove();
  openGloss = null;
}

function showGloss(button, wrap, seg) {
  const same = openGloss && openGloss.button === button;
  closeGloss();
  if (same) return;
  const popover = h(
    'div',
    { class: 'popover', role: 'status' },
    h('div', { class: 'pw', lang: 'en' }, seg.text),
    h('div', { class: 'pm', lang: 'hi' }, seg.meaning),
  );
  wrap.append(popover);
  const bw = button.offsetWidth;
  const left = Math.max(0, Math.min(button.offsetLeft + bw / 2 - popover.offsetWidth / 2, wrap.clientWidth - popover.offsetWidth));
  popover.style.left = `${left}px`;
  popover.style.top = `${button.offsetTop + button.offsetHeight + 6}px`;
  button.setAttribute('aria-expanded', 'true');
  openGloss = { button, popover };
}

document.addEventListener('click', (e) => {
  if (openGloss && !openGloss.button.contains(e.target) && !openGloss.popover.contains(e.target)) closeGloss();
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') closeGloss();
});

function renderReading() {
  openGloss = null;
  const passage = String(content.passage ?? '');
  const wrap = h('div', { class: 'passage-wrap' });
  const p = h('p', { class: 'passage', lang: 'en' });
  const segments = settings.show_hints ? glossarySegments(passage, content.glossary) : [{ text: passage }];
  for (const seg of segments) {
    if (!seg.meaning) {
      p.append(seg.text);
      continue;
    }
    const b = h('button', {
      type: 'button',
      class: 'gloss',
      'aria-expanded': 'false',
      'aria-label': `${seg.text}: ${t('meaning')}`,
    }, seg.text);
    b.addEventListener('click', (e) => {
      e.stopPropagation();
      showGloss(b, wrap, seg);
    });
    p.append(b);
  }
  wrap.append(p);
  root.append(
    h(
      'section',
      { class: 'card' },
      h('div', { class: 'row' }, h('button', {
        type: 'button',
        class: 'sm',
        disabled: !tts.supported,
        onclick: () => tts.speak(passage, false),
      }, ICONS.play(), bi('read_passage')), h('button', {
        type: 'button',
        class: 'sm',
        disabled: !tts.supported,
        onclick: () => tts.stop(),
      }, ICONS.stop(), bi('stop_audio'))),
      h('div', { class: 'row' }, wrap),
    ),
  );

  const questions = Array.isArray(content.questions) ? content.questions : [];
  const list = h('div', { class: 'items', style: 'margin-top:12px' });
  questions.forEach((q, qi) => {
    const options = Array.isArray(q?.options) ? q.options : [];
    const legendChildren = [
      h('div', { class: 'card-label' }, bi('question_n', { n: qi + 1 })),
      h('div', { lang: 'en' }, String(q?.prompt ?? '')),
    ];
    if (settings.show_hints && q?.prompt_hi) {
      legendChildren.push(h('div', { class: 'hint', lang: 'hi' }, q.prompt_hi));
    }
    const fs = h('fieldset', { disabled: state.submitted }, h('legend', {}, ...legendChildren));
    options.forEach((opt, oi) => {
      const checked = state.selected[qi] === oi;
      const input = h('input', {
        type: 'radio',
        name: `q${qi}`,
        value: String(oi),
        checked,
        onchange: () => {
          state.selected[qi] = oi;
          persist();
          for (const lab of fs.querySelectorAll('.option')) {
            lab.classList.toggle('selected', lab.querySelector('input')?.checked === true);
          }
        },
      });
      fs.append(h('label', { class: `option${checked ? ' selected' : ''}` }, input, h('span', { lang: 'en' }, String(opt))));
    });
    list.append(h('section', { class: 'card' }, fs));
  });
  root.append(list);
  root.append(
    gradedFooter(
      () => ({ selected: questions.map((_, i) => (Number.isInteger(state.selected[i]) ? state.selected[i] : null)) }),
      () => questions.some((_, i) => Number.isInteger(state.selected[i])),
    ),
  );
}

// ----------------------------------------------------------------- writing

function tipNodes(text) {
  const tips = writingTips(text);
  if (tips.length === 0) {
    return tokens(text).length ? [h('li', { class: 'good' }, bi('looks_good'))] : [];
  }
  return tips.map((tip) =>
    h('li', {}, bi(`tip_${tip.kind}`, { next: tip.next, expected: tip.expected, article: tip.article })),
  );
}

function renderWriting() {
  const list = h('div', { class: 'items' });
  items().forEach((item, i) => {
    const tipsEl = h('ul', { class: 'tips', 'aria-live': 'polite' }, tipNodes(state.answers[i] ?? ''));
    let tipTimer = null;
    const area = h('textarea', {
      rows: 2,
      value: state.answers[i] ?? '',
      placeholder: t('type_here'),
      autocapitalize: 'off',
      spellcheck: 'false',
      disabled: state.submitted,
      'aria-label': item?.prompt_en || item?.prompt_hi || t('item_n', { n: i + 1 }),
      oninput: (e) => {
        state.answers[i] = e.target.value;
        persist();
        clearTimeout(tipTimer);
        tipTimer = setTimeout(() => tipsEl.replaceChildren(...tipNodes(state.answers[i] ?? '')), 300);
      },
    });
    const prompt = h('div', { class: 'say', style: 'font-size:18px', lang: 'hi' }, String(item?.prompt_hi ?? ''));
    const promptEn =
      lang === 'en' && item?.prompt_en ? h('div', { class: 'hint', lang: 'en' }, item.prompt_en) : null;
    list.append(
      h(
        'section',
        { class: 'card' },
        h('div', { class: 'card-label' }, bi('item_n', { n: i + 1 })),
        prompt,
        promptEn,
        h('div', { class: 'field row' }, area),
        tipsEl,
        hintEl(item?.hint_hi),
      ),
    );
  });
  root.append(list);
  root.append(
    gradedFooter(
      () => ({ answers: items().map((_, i) => String(state.answers[i] ?? '')) }),
      () => items().some((_, i) => String(state.answers[i] ?? '').trim() !== ''),
    ),
  );
}

// ----------------------------------------------------------------- builder

function renderBuilder() {
  const list = h('div', { class: 'items' });
  items().forEach((item, i) => {
    const tiles = Array.isArray(item?.tiles) ? item.tiles.map(String) : [];
    const order = (Array.isArray(state.orders[i]) ? state.orders[i] : []).filter(
      (x) => Number.isInteger(x) && x >= 0 && x < tiles.length,
    );
    state.orders[i] = order;
    const locked = state.submitted;
    const update = (next) => {
      state.orders[i] = next;
      persist();
      render();
    };
    const built = h('div', { class: 'built', 'aria-label': t('builder_empty') });
    if (order.length === 0) built.append(h('span', { class: 'placeholder' }, bi('builder_empty')));
    order.forEach((ti, pos) => {
      built.append(
        h('button', {
          type: 'button',
          class: 'tile',
          lang: 'en',
          disabled: locked,
          onclick: () => update(order.filter((_, p) => p !== pos)),
        }, tiles[ti]),
      );
    });
    const bank = h('div', { class: 'bank' });
    tiles.forEach((word, ti) => {
      const used = order.includes(ti);
      bank.append(
        h('button', {
          type: 'button',
          class: `tile${used ? ' used' : ''}`,
          lang: 'en',
          disabled: locked || used,
          'aria-hidden': used ? 'true' : null,
          onclick: () => update([...order, ti]),
        }, word),
      );
    });
    list.append(
      h(
        'section',
        { class: 'card' },
        h('div', { class: 'card-label' }, bi('item_n', { n: i + 1 })),
        hintEl(item?.hint_hi),
        h('div', { class: 'row' }, built),
        bank,
        h('div', { class: 'row' }, h('button', {
          type: 'button',
          class: 'sm',
          disabled: locked || order.length === 0,
          onclick: () => update([]),
        }, ICONS.reset(), bi('reset'))),
      ),
    );
  });
  root.append(list);
  root.append(
    gradedFooter(
      () => ({ orders: items().map((_, i) => (Array.isArray(state.orders[i]) ? state.orders[i] : [])) }),
      () => items().some((_, i) => Array.isArray(state.orders[i]) && state.orders[i].length > 0),
    ),
  );
}

// -------------------------------------------------------------- read aloud

function ui(i) {
  if (!itemUi.has(i)) itemUi.set(i, {});
  return itemUi.get(i);
}

async function ensureCapability(name, reasonKey) {
  if (granted.has(name)) return true;
  const reason = `${str(reasonKey, 'hi')} / ${str(reasonKey, 'en')}`;
  const res = await alex.requestCapability(name, reason);
  if (res && res.granted) {
    granted.add(name);
    return true;
  }
  return false;
}

async function refreshSpeechPackStatus() {
  const code = targetLangCode();
  speechPack.lang = code;
  try {
    const res = await alex.emitEvent('speech_pack_status', { lang: code });
    speechPack.loaded = true;
    if (res && typeof res === 'object') {
      speechPack.pack = res.pack ?? null;
      speechPack.metered = Boolean(res.metered);
    }
  } catch {
    speechPack.loaded = true;
  }
  if (content.activity === 'read_aloud') render();
}

async function downloadSpeechPack(pendingCheck = null) {
  if (speechPack.downloading) return;
  const code = speechPack.pack?.lang || targetLangCode();
  speechPack.downloading = true;
  speechPack.error = null;
  speechPack.downloaded = 0;
  speechPack.total = speechPack.pack?.download_bytes || speechPack.pack?.size_bytes || 0;
  speechPack.dismissedPrompt = false;
  if (pendingCheck) speechPack.pendingCheck = pendingCheck;
  render();
  try {
    const res = await alex.emitEvent('speech_pack_install', { lang: code });
    if (res && typeof res === 'object' && res.pack) {
      speechPack.pack = res.pack;
    } else if (speechPack.pack) {
      speechPack.pack = { ...speechPack.pack, installed: true, download_bytes: 0 };
    }
    speechPack.downloading = false;
    speechPack.downloaded = speechPack.total;
    for (const u of itemUi.values()) u.packMissing = false;
    const toRun = speechPack.pendingCheck;
    speechPack.pendingCheck = null;
    render();
    if (toRun && recordings.has(toRun.index)) {
      void checkPronunciation(toRun.index, toRun.text);
    }
  } catch (e) {
    speechPack.downloading = false;
    speechPack.error = errText(e);
    speechPack.pendingCheck = null;
    render();
  }
}

function updateSpeechPackProgressDom() {
  const pct = speechPack.total > 0
    ? Math.max(0, Math.min(100, Math.round((speechPack.downloaded / speechPack.total) * 100)))
    : 0;
  document.querySelectorAll('[data-pack-bar]').forEach((el) => {
    el.style.width = `${pct}%`;
  });
  document.querySelectorAll('[data-pack-pct]').forEach((el) => {
    el.replaceChildren(bi('downloading_model', { pct }));
  });
  document.querySelectorAll('[data-pack-bytes]').forEach((el) => {
    el.textContent = speechPack.total > 0
      ? `${formatBytes(speechPack.downloaded)} / ${formatBytes(speechPack.total)}`
      : formatBytes(speechPack.downloaded);
  });
}

function pickRecorderMime() {
  if (typeof MediaRecorder === 'undefined') return null;
  const candidates = ['audio/webm;codecs=opus', 'audio/webm', 'audio/mp4', 'audio/ogg;codecs=opus', 'audio/ogg'];
  if (typeof MediaRecorder.isTypeSupported !== 'function') return '';
  return candidates.find((m) => MediaRecorder.isTypeSupported(m)) ?? '';
}

function stopPlayback() {
  if (!activePlayback) return;
  try {
    activePlayback.audio.pause();
  } catch (_) {}
  activePlayback = null;
}

function togglePlayback(i) {
  const rec = recordings.get(i);
  if (!rec) return;
  if (activePlayback && activePlayback.index === i && activePlayback.playing) {
    stopPlayback();
    render();
    return;
  }
  stopPlayback();
  tts.stop();
  const audio = new Audio(rec.url);
  const pb = { index: i, audio, playing: true, progress: 0 };
  activePlayback = pb;
  audio.addEventListener('timeupdate', () => {
    if (activePlayback !== pb) return;
    const dur = Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : (rec.durationSec || 1);
    pb.progress = Math.max(0, Math.min(1, audio.currentTime / dur));
    const bars = document.querySelectorAll(`[data-play-bars="${i}"] .play-bar`);
    const litCount = Math.round(pb.progress * bars.length);
    bars.forEach((b, idx) => b.classList.toggle('is-played', idx < litCount));
  });
  audio.addEventListener('ended', () => {
    if (activePlayback === pb) {
      activePlayback = null;
      render();
    }
  });
  void audio.play().catch(() => {
    if (activePlayback === pb) {
      activePlayback = null;
      render();
    }
  });
  render();
}

async function extractPeaksAndDuration(blob) {
  const AC = window.AudioContext || window.webkitAudioContext;
  if (!AC) return { peaks: null, durationSec: 0 };
  const ctx = new AC();
  try {
    const data = await blob.arrayBuffer();
    const decoded = await new Promise((resolve, reject) => {
      const p = ctx.decodeAudioData(data, resolve, reject);
      if (p && typeof p.then === 'function') p.then(resolve, reject);
    });
    const samples = decoded.getChannelData(0);
    const step = Math.max(1, Math.floor(samples.length / PLAYBACK_BAR_COUNT));
    const peaks = [];
    for (let b = 0; b < PLAYBACK_BAR_COUNT; b++) {
      let max = 0;
      const start = b * step;
      const end = Math.min(samples.length, start + step);
      for (let j = start; j < end; j++) {
        const v = Math.abs(samples[j]);
        if (v > max) max = v;
      }
      peaks.push(max);
    }
    const peakMax = Math.max(0.05, ...peaks);
    return {
      peaks: peaks.map((v) => Math.max(0.15, v / peakMax)),
      durationSec: decoded.duration || 0,
    };
  } catch {
    return { peaks: null, durationSec: 0 };
  } finally {
    void ctx.close?.();
  }
}

function startWaveformLoop(recSession) {
  const AC = window.AudioContext || window.webkitAudioContext;
  if (!AC) return;
  try {
    const audioCtx = new AC();
    const source = audioCtx.createMediaStreamSource(recSession.stream);
    const analyser = audioCtx.createAnalyser();
    analyser.fftSize = 256;
    analyser.smoothingTimeConstant = 0.65;
    source.connect(analyser);
    recSession.audioCtx = audioCtx;
    recSession.analyser = analyser;

    const timeData = new Uint8Array(analyser.frequencyBinCount);
    const history = new Array(WAVE_BAR_COUNT).fill(0.12);

    const frame = () => {
      if (activeRecorder !== recSession) return;
      analyser.getByteTimeDomainData(timeData);
      let sumSq = 0;
      for (let k = 0; k < timeData.length; k++) {
        const norm = (timeData[k] - 128) / 128;
        sumSq += norm * norm;
      }
      const rms = Math.sqrt(sumSq / timeData.length);
      if (rms >= QUIET_MIC_THRESHOLD) {
        recSession.heardSignal = true;
      }
      const level = Math.min(1, rms * 5.2);
      history.shift();
      history.push(Math.max(0.12, level));

      const bars = document.querySelectorAll(`[data-live-wave="${recSession.index}"] .wave-bar`);
      bars.forEach((bar, idx) => {
        const hPx = Math.max(4, Math.round(4 + history[idx] * 26));
        bar.style.height = `${hPx}px`;
      });

      const hintNode = document.getElementById(`rec-hint-${recSession.index}`);
      if (hintNode) {
        const isQuiet = !recSession.heardSignal && Date.now() - recSession.startedAt > QUIET_MIC_DELAY_MS;
        if (isQuiet !== recSession.quietShown) {
          recSession.quietShown = isQuiet;
          hintNode.className = `rec-hint${isQuiet ? ' is-quiet' : ''}`;
          hintNode.replaceChildren(bi(isQuiet ? 'mic_quiet_hint' : 'mic_active_hint'));
        }
      }

      recSession.rafId = requestAnimationFrame(frame);
    };
    recSession.rafId = requestAnimationFrame(frame);
  } catch {
    // Web Audio unavailable — recording still proceeds with timer.
  }
}

async function startRecording(i) {
  const u = ui(i);
  u.error = null;
  if (activeRecorder) stopRecording();
  stopPlayback();
  tts.stop();
  activeItemIndex = i;
  const mime = pickRecorderMime();
  if (mime === null || !navigator.mediaDevices?.getUserMedia) {
    u.error = bi('recorder_unavailable');
    render();
    return;
  }
  try {
    if (!(await ensureCapability('microphone', 'mic_reason'))) {
      u.error = bi('mic_denied');
      render();
      return;
    }
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    const recorder = mime ? new MediaRecorder(stream, { mimeType: mime }) : new MediaRecorder(stream);
    const chunks = [];
    const startedAt = Date.now();
    recorder.addEventListener('dataavailable', (e) => {
      if (e.data && e.data.size > 0) chunks.push(e.data);
    });
    recorder.addEventListener('stop', () => {
      for (const track of stream.getTracks()) track.stop();
      const type = recorder.mimeType || mime || 'audio/webm';
      const blob = new Blob(chunks, { type });
      const elapsedSec = Math.max(1, (Date.now() - startedAt) / 1000);
      if (blob.size > 0) {
        const prev = recordings.get(i);
        if (prev) URL.revokeObjectURL(prev.url);
        const recEntry = {
          blob,
          url: URL.createObjectURL(blob),
          mime: type.split(';')[0],
          peaks: null,
          durationSec: elapsedSec,
        };
        recordings.set(i, recEntry);
        state.recorded[i] = true;
        state.sent[i] = false;
        state.checks[i] = null;
        Object.assign(ui(i), { packMissing: false, unavailable: false, error: null });
        persist();
        maybeComplete();
        void extractPeaksAndDuration(blob).then(({ peaks, durationSec }) => {
          if (recordings.get(i) === recEntry) {
            recEntry.peaks = peaks;
            if (durationSec > 0) recEntry.durationSec = durationSec;
            render();
          }
        });
      }
      render();
    });
    recorder.start();
    const recSession = {
      index: i,
      recorder,
      stream,
      startedAt,
      heardSignal: false,
      quietShown: false,
      rafId: null,
      audioCtx: null,
      analyser: null,
      timer: setTimeout(stopRecording, MAX_RECORD_MS),
      tick: setInterval(() => {
        const el = document.getElementById(`rec-time-${i}`);
        if (el) el.textContent = `${formatSec((Date.now() - startedAt) / 1000)} / 0:30`;
      }, 250),
    };
    activeRecorder = recSession;
    render();
    startWaveformLoop(recSession);
    return;
  } catch (e) {
    u.error = bi('mic_error', { error: errText(e) });
  }
  render();
}

function stopRecording() {
  const a = activeRecorder;
  if (!a) return;
  activeRecorder = null;
  clearTimeout(a.timer);
  clearInterval(a.tick);
  if (a.rafId !== null) cancelAnimationFrame(a.rafId);
  if (a.audioCtx) void a.audioCtx.close?.();
  try {
    if (a.recorder.state !== 'inactive') a.recorder.stop();
    else for (const track of a.stream.getTracks()) track.stop();
  } catch (_) {
    for (const track of a.stream.getTracks()) track.stop();
  }
  render();
}

function maybeComplete() {
  const n = items().length;
  if (n === 0 || state.completed) return;
  for (let i = 0; i < n; i++) if (!state.recorded[i]) return;
  state.completed = true;
  persist();
  void alex.complete(1).catch(() => {});
}

async function decodeToPcm16Base64(blob) {
  const AC = window.AudioContext || window.webkitAudioContext;
  const OAC = window.OfflineAudioContext || window.webkitOfflineAudioContext;
  if (!AC || !OAC) throw new Error('Web Audio is not available');
  const data = await blob.arrayBuffer();
  const ctx = new AC();
  let decoded;
  try {
    decoded = await new Promise((resolve, reject) => {
      const p = ctx.decodeAudioData(data, resolve, reject);
      if (p && typeof p.then === 'function') p.then(resolve, reject);
    });
  } finally {
    void ctx.close?.();
  }
  const length = Math.max(1, Math.ceil(decoded.duration * SPEECH_SAMPLE_RATE));
  const offline = new OAC(1, length, SPEECH_SAMPLE_RATE);
  const src = offline.createBufferSource();
  src.buffer = decoded;
  src.connect(offline.destination);
  src.start(0);
  const rendered = await new Promise((resolve, reject) => {
    offline.oncomplete = (e) => resolve(e.renderedBuffer);
    const p = offline.startRendering();
    if (p && typeof p.then === 'function') p.then(resolve, reject);
  });
  return bytesToBase64(floatToPcm16LE(rendered.getChannelData(0)));
}

async function checkPronunciation(i, text) {
  const rec = recordings.get(i);
  const u = ui(i);
  if (!rec || u.busy) return;

  // If we already know the language pack isn't installed, prompt inline right here.
  if (speechPack.loaded && speechPack.pack && !speechPack.pack.installed) {
    u.packMissing = true;
    speechPack.dismissedPrompt = false;
    speechPack.pendingCheck = { index: i, text };
    render();
    return;
  }

  Object.assign(u, { error: null, packMissing: false, unavailable: false, busy: 'check' });
  render();
  try {
    if (!(await ensureCapability('ml_inference', 'ml_reason'))) {
      u.error = bi('ml_denied');
      return;
    }
    const pcm16 = await decodeToPcm16Base64(rec.blob);
    const res = await alex.emitEvent('speech_check', {
      lang: targetLangCode(),
      text,
      pcm16_b64: pcm16,
      sample_rate: SPEECH_SAMPLE_RATE,
    });
    if (!res || typeof res !== 'object' || !Array.isArray(res.words)) {
      u.unavailable = true;
      return;
    }
    state.checks[i] = {
      heard: typeof res.heard === 'string' ? res.heard : '',
      overall: typeof res.overall === 'number' ? res.overall : null,
      words: res.words
        .filter((w) => w && typeof w.word === 'string')
        .map((w) => ({
          word: w.word,
          status: ['clear', 'unclear', 'missed'].includes(w.status) ? w.status : 'unclear',
        })),
    };
    persist();
  } catch (e) {
    const msg = errText(e);
    if (msg.includes('speech_pack_missing')) {
      u.packMissing = true;
      speechPack.dismissedPrompt = false;
      speechPack.pendingCheck = { index: i, text };
      if (!speechPack.loaded) void refreshSpeechPackStatus();
    } else {
      u.error = bi('check_failed', { error: msg });
    }
  } finally {
    u.busy = null;
    render();
  }
}

async function sendToInstructor(i, text) {
  const rec = recordings.get(i);
  const u = ui(i);
  if (!rec || u.busy) return;
  Object.assign(u, { error: null, busy: 'send' });
  render();
  try {
    const bytes = new Uint8Array(await rec.blob.arrayBuffer());
    await alex.submit(
      {
        files: [
          {
            name: `item-${i + 1}.${extForMime(rec.mime)}`,
            mime: rec.mime,
            size: rec.blob.size,
            data_b64: bytesToBase64(bytes),
          },
        ],
        comment: `Read aloud: "${text}"`,
        text,
      },
      { type: 'irl_review', skills: Array.isArray(content.skills) ? content.skills : [] },
    );
    state.sent[i] = true;
    persist();
  } catch (e) {
    u.error = bi('send_failed', { error: errText(e) });
  } finally {
    u.busy = null;
    render();
  }
}

function speechPackBanner(pendingIndex, pendingText, forceShow = false) {
  const pack = speechPack.pack;
  const packName = pack?.name || (targetLangCode() === 'en' ? 'English' : targetLangCode().toUpperCase());
  const sizeLabel = formatBytes(pack?.download_bytes || pack?.size_bytes || 0);

  if (speechPack.downloading) {
    const pct = speechPack.total > 0
      ? Math.max(0, Math.min(100, Math.round((speechPack.downloaded / speechPack.total) * 100)))
      : 0;
    return h(
      'div',
      { class: 'pack-banner', role: 'status', 'aria-live': 'polite' },
      h('div', { class: 'pack-title', 'data-pack-pct': '1' }, bi('downloading_model', { pct })),
      h('div', { class: 'pack-progress-track' }, h('div', { class: 'pack-progress-fill', 'data-pack-bar': '1', style: `width:${pct}%` })),
      h(
        'div',
        { class: 'pack-progress-meta' },
        h('span', { 'data-pack-bytes': '1' }, speechPack.total > 0 ? `${formatBytes(speechPack.downloaded)} / ${formatBytes(speechPack.total)}` : ''),
        speechPack.pendingCheck ? h('span', {}, bi('downloading_auto_check')) : null,
      ),
    );
  }

  if (speechPack.error) {
    return h(
      'div',
      { class: 'notice bad' },
      bi('download_failed', { error: speechPack.error }),
      h(
        'div',
        { class: 'actions' },
        h('button', {
          type: 'button',
          class: 'primary sm',
          onclick: () => void downloadSpeechPack(pendingText ? { index: pendingIndex, text: pendingText } : null),
        }, ICONS.download(), bi('retry_download')),
      ),
    );
  }

  if (!pack || pack.installed) return null;
  if (!forceShow && speechPack.dismissedPrompt) return null;

  return h(
    'div',
    { class: 'pack-banner' },
    h('div', { class: 'pack-title' }, bi('model_pack_title', { name: packName })),
    h('div', { class: 'pack-desc' }, bi('model_pack_prompt', { name: packName, size: sizeLabel })),
    speechPack.metered ? h('div', { class: 'pack-desc' }, bi('model_pack_metered_note')) : null,
    h(
      'div',
      { class: 'row' },
      h('button', {
        type: 'button',
        class: 'primary sm',
        onclick: () => void downloadSpeechPack(pendingText && recordings.has(pendingIndex) ? { index: pendingIndex, text: pendingText } : null),
      }, ICONS.download(), bi('download_model', { size: sizeLabel })),
      !forceShow ? h('button', {
        type: 'button',
        class: 'sm',
        onclick: () => {
          speechPack.dismissedPrompt = true;
          render();
        },
      }, bi('skip_for_now')) : null,
    ),
  );
}

function railSpeechPackCard() {
  const pack = speechPack.pack;
  if (!pack && !speechPack.downloading) return null;
  const packName = pack?.name || (targetLangCode() === 'en' ? 'English' : targetLangCode().toUpperCase());
  const sizeLabel = formatBytes(pack?.download_bytes || pack?.size_bytes || 0);

  if (speechPack.downloading) {
    const pct = speechPack.total > 0
      ? Math.max(0, Math.min(100, Math.round((speechPack.downloaded / speechPack.total) * 100)))
      : 0;
    return h(
      'div',
      { class: 'pack-card' },
      h('div', { class: 'pack-title' }, bi('model_pack_title', { name: packName })),
      h('div', { class: 'pack-progress-meta' }, h('span', { 'data-pack-pct': '1' }, bi('downloading_model', { pct }))),
      h('div', { class: 'pack-progress-track' }, h('div', { class: 'pack-progress-fill', 'data-pack-bar': '1', style: `width:${pct}%` })),
      h('div', { class: 'pack-progress-meta' }, h('span', { 'data-pack-bytes': '1' }, speechPack.total > 0 ? `${formatBytes(speechPack.downloaded)} / ${formatBytes(speechPack.total)}` : '')),
    );
  }

  if (pack.installed) {
    return h(
      'div',
      { class: 'pack-card' },
      h('span', { class: 'pill ok' }, ICONS.check(), bi('model_ready_offline', { name: packName })),
      h('div', { class: 'muted', style: 'font-size:11.5px;margin-top:6px' }, bi('model_offline_sub')),
    );
  }

  return h(
    'div',
    { class: 'pack-card' },
    h('div', { class: 'pack-title' }, bi('model_pack_title', { name: packName })),
    h('div', { class: 'pack-desc', style: 'margin-bottom:8px' }, bi('model_pack_prompt', { name: packName, size: sizeLabel })),
    h('button', {
      type: 'button',
      class: 'primary sm',
      style: 'width:100%',
      onclick: () => void downloadSpeechPack(),
    }, ICONS.download(), bi('download_model', { size: sizeLabel })),
  );
}

function checkResult(i, text) {
  const u = ui(i);
  const res = state.checks[i];
  if (u.packMissing) {
    const inlineBanner = speechPackBanner(i, text, true);
    if (inlineBanner) return inlineBanner;
    return h(
      'div',
      { class: 'notice warn' },
      bi('pack_missing'),
      h('div', { class: 'actions' }, h('button', {
        type: 'button',
        class: 'primary sm',
        onclick: () => void downloadSpeechPack({ index: i, text }),
      }, ICONS.download(), bi('download_now'))),
    );
  }
  if (u.unavailable) return h('div', { class: 'notice' }, bi('check_unavailable'));
  if (!res) return null;
  const legend = h(
    'div',
    { class: 'legend' },
    h('span', { class: 'w clear' }, t('status_clear')),
    h('span', { class: 'w unclear' }, t('status_unclear')),
    h('span', { class: 'w missed' }, t('status_missed')),
  );
  return h(
    'div',
    { class: 'result' },
    typeof res.overall === 'number'
      ? h('div', {}, h('span', { class: 'score-badge' }, bi('clarity', { pct: Math.round(Math.max(0, Math.min(1, res.overall)) * 100) })))
      : null,
    h('div', { class: 'words', lang: 'en' }, res.words.map((w) => h('span', { class: `w ${w.status}`, title: t(`status_${w.status}`) }, w.word))),
    legend,
    res.heard ? h('div', { class: 'heard' }, h('b', {}, t('heard') + ': '), h('span', { lang: 'en' }, `“${res.heard}”`)) : null,
    h('div', { class: 'disclaimer' }, bi('disclaimer')),
  );
}

function renderPlaybackBox(i, rec) {
  const isPlaying = Boolean(activePlayback && activePlayback.index === i && activePlayback.playing);
  const peaks = rec.peaks || Array.from({ length: PLAYBACK_BAR_COUNT }, (_, idx) => 0.28 + ((idx * 17) % 10) * 0.06);
  const lit = isPlaying && activePlayback ? Math.round(activePlayback.progress * peaks.length) : 0;
  return h(
    'div',
    { class: 'compare-box' },
    h(
      'div',
      { class: 'compare-label' },
      bi('your_recording'),
      h('span', { class: 'rec-timer', style: 'font-size:11px' }, formatSec(rec.durationSec || 0)),
    ),
    h(
      'div',
      { class: 'play-wave' },
      h(
        'button',
        { type: 'button', class: 'sm', onclick: () => togglePlayback(i), 'aria-label': t(isPlaying ? 'pause_take' : 'play_take') },
        isPlaying ? ICONS.pause() : ICONS.play(),
        bi(isPlaying ? 'pause_take' : 'play_take'),
      ),
      h(
        'div',
        { class: 'play-bars', 'data-play-bars': String(i), 'aria-hidden': 'true' },
        peaks.map((amp, idx) => h('span', {
          class: `play-bar${idx < lit ? ' is-played' : ''}`,
          style: `height:${Math.max(4, Math.round(amp * 22))}px`,
        })),
      ),
    ),
  );
}

function renderReadAloud() {
  const list = items();
  if (list.length === 0) return;
  if (activeItemIndex >= list.length) activeItemIndex = 0;

  const i = activeItemIndex;
  const item = list[i];
  const text = String(item?.text ?? '');
  const rec = recordings.get(i);
  const u = ui(i);
  const isRecording = Boolean(activeRecorder && activeRecorder.index === i);
  const recordedCount = list.filter((_, idx) => Boolean(state.recorded[idx])).length;

  // Mobile step pills (shown < 720px)
  const mobileSteps = h(
    'div',
    { class: 'mobile-steps', role: 'tablist' },
    list.map((_, idx) => {
      const done = Boolean(state.recorded[idx]);
      const chk = state.checks[idx];
      const pct = chk && typeof chk.overall === 'number' ? `${Math.round(chk.overall * 100)}%` : null;
      return h(
        'button',
        {
          type: 'button',
          class: `step-pill${idx === i ? ' is-active' : ''}${done ? ' is-done' : ''}`,
          role: 'tab',
          'aria-selected': String(idx === i),
          onclick: () => {
            if (activeRecorder && activeRecorder.index !== idx) stopRecording();
            stopPlayback();
            activeItemIndex = idx;
            render();
          },
        },
        done ? `✓ ${idx + 1}${pct ? ` · ${pct}` : ''}` : `${idx + 1}`,
      );
    }),
  );

  // Desktop left rail (sentence queue + speech pack card)
  const rail = h(
    'aside',
    { class: 'studio-rail' },
    h(
      'div',
      {},
      h('div', { class: 'rail-heading' }, bi('sentences_heading', { n: list.length })),
      h(
        'div',
        { class: 'queue-list', role: 'tablist' },
        list.map((it, idx) => {
          const isAct = idx === i;
          const isRecItem = Boolean(activeRecorder && activeRecorder.index === idx);
          const chk = state.checks[idx];
          let statusPill = null;
          if (isRecItem) {
            statusPill = h('span', { class: 'pill rec' }, '● REC');
          } else if (chk && typeof chk.overall === 'number') {
            statusPill = h('span', { class: 'pill ok' }, `${Math.round(chk.overall * 100)}%`);
          } else if (state.recorded[idx]) {
            statusPill = h('span', { class: 'pill ok' }, '✓ ', t('recorded_badge'));
          }
          return h(
            'button',
            {
              type: 'button',
              class: `queue-btn${isAct ? ' is-active' : ''}`,
              role: 'tab',
              'aria-selected': String(isAct),
              onclick: () => {
                if (activeRecorder && activeRecorder.index !== idx) stopRecording();
                stopPlayback();
                activeItemIndex = idx;
                render();
              },
            },
            h('div', { class: 'queue-top' }, h('span', {}, `#${idx + 1}`), statusPill),
            h('div', { class: 'queue-text', lang: 'en' }, String(it?.text ?? '')),
          );
        }),
      ),
    ),
    railSpeechPackCard(),
  );

  // Active Voice Lab Stage (Right on desktop, Main card on phone)
  const stageCard = h(
    'section',
    { class: 'studio-card' },
    h(
      'div',
      { class: 'studio-top' },
      h('span', { class: 'card-label', style: 'margin:0' }, bi('item_n', { n: i + 1 }), ' · ', bi('step_of', { n: i + 1, total: list.length })),
      h('div', { class: 'row' }, ...listenButtons(text, true)),
    ),
    h('p', { class: 'say', lang: 'en' }, text),
    coachTipEl(item?.hint_hi),
  );

  // Inline model download prompt / live progress (never redirects to Settings)
  if (!u.packMissing) {
    const inlinePack = speechPackBanner(i, text, false);
    if (inlinePack) stageCard.append(inlinePack);
  }

  // Recording / Waveform stage
  if (isRecording) {
    const waveBars = Array.from({ length: WAVE_BAR_COUNT }, () => h('span', { class: 'wave-bar' }));
    stageCard.append(
      h(
        'div',
        { class: 'rec-box' },
        h('span', { class: 'rec-dot', 'aria-hidden': 'true' }),
        h('div', { class: 'wave-bars', 'data-live-wave': String(i), 'aria-hidden': 'true' }, waveBars),
        h('span', { class: 'rec-timer', id: `rec-time-${i}` }, `${formatSec((Date.now() - activeRecorder.startedAt) / 1000)} / 0:30`),
        h('button', { type: 'button', class: 'danger sm', onclick: stopRecording }, ICONS.stop(), bi('stop_recording')),
      ),
      h('div', { class: `rec-hint${activeRecorder.quietShown ? ' is-quiet' : ''}`, id: `rec-hint-${i}`, role: 'status' }, bi(activeRecorder.quietShown ? 'mic_quiet_hint' : 'mic_active_hint')),
    );
  } else {
    const recordBtn = h(
      'button',
      {
        type: 'button',
        class: rec || state.recorded[i] ? '' : 'primary',
        disabled: Boolean(u.busy),
        onclick: () => void startRecording(i),
      },
      ICONS.mic(),
      bi(rec || state.recorded[i] ? 'record_again' : 'record'),
    );
    stageCard.append(h('div', { class: 'row' }, recordBtn));
  }

  // Playback waveform comparison + Check / Send actions
  if (rec && !isRecording) {
    stageCard.append(
      h(
        'div',
        { class: 'compare-grid' },
        h(
          'div',
          { class: 'compare-box' },
          h('div', { class: 'compare-label' }, bi('model_audio')),
          h('div', { class: 'row' }, ...listenButtons(text, true).slice(0, 1)),
        ),
        renderPlaybackBox(i, rec),
      ),
      h(
        'div',
        { class: 'row', style: 'margin-top:12px' },
        h(
          'button',
          {
            type: 'button',
            class: state.checks[i] ? 'sm' : 'primary sm',
            disabled: Boolean(u.busy) || speechPack.downloading,
            onclick: () => void checkPronunciation(i, text),
          },
          ICONS.check(),
          bi(u.busy === 'check' ? 'checking' : 'check_pronunciation'),
        ),
        state.sent[i]
          ? h('span', { class: 'status' }, ICONS.check(), bi('sent'))
          : h(
            'button',
            {
              type: 'button',
              class: 'sm',
              disabled: Boolean(u.busy),
              onclick: () => void sendToInstructor(i, text),
            },
            ICONS.send(),
            bi(u.busy === 'send' ? 'sending' : 'send_instructor'),
          ),
      ),
    );
  } else if (state.recorded[i] && !isRecording) {
    stageCard.append(h('div', { class: 'hint' }, bi('recorded_earlier')));
    if (state.sent[i]) stageCard.append(h('div', { class: 'row status', style: 'margin-top:8px' }, ICONS.check(), bi('sent')));
  }

  if (u.error) stageCard.append(h('div', { class: 'notice bad', style: 'margin-top:10px' }, u.error));
  const result = checkResult(i, text);
  if (result) stageCard.append(result);

  const navFooter = list.length > 1
    ? h(
      'div',
      { class: 'studio-nav' },
      h('button', {
        type: 'button',
        class: 'sm',
        disabled: i === 0,
        onclick: () => {
          if (activeRecorder) stopRecording();
          stopPlayback();
          activeItemIndex = Math.max(0, i - 1);
          render();
        },
      }, '‹ ', bi('prev_item')),
      h('span', { class: 'muted', style: 'font-size:12px' }, bi('recorded_count', { done: recordedCount, total: list.length })),
      h('button', {
        type: 'button',
        class: 'sm',
        disabled: i >= list.length - 1,
        onclick: () => {
          if (activeRecorder) stopRecording();
          stopPlayback();
          activeItemIndex = Math.min(list.length - 1, i + 1);
          render();
        },
      }, bi('next_item'), ' ›'),
    )
    : null;

  const mainCol = h('div', { style: 'min-width:0' }, stageCard, navFooter);
  if (state.completed) {
    mainCol.append(h('div', { class: 'notice ok', style: 'margin-top:12px' }, bi('all_recorded')));
  }

  root.append(mobileSteps, h('div', { class: 'studio-layout' }, rail, mainCol));
}

const RENDERERS = {
  dictation: renderDictation,
  reading: renderReading,
  writing: renderWriting,
  builder: renderBuilder,
  read_aloud: renderReadAloud,
};

// ------------------------------------------------------------- host wiring

alex.onHost((msg) => {
  if (!msg || typeof msg !== 'object') return;
  const payload = msg.payload && typeof msg.payload === 'object' ? msg.payload : {};
  if (msg.type === 'init') {
    content = payload.content && typeof payload.content === 'object' ? payload.content : {};
    settings = readSettings(payload.settings);
    state = restoreState(payload.state, String(content.activity ?? ''));
    lang = state.lang === 'en' || state.lang === 'hi' ? state.lang : settings.ui_language;
    granted = new Set(Array.isArray(payload.granted_capabilities) ? payload.granted_capabilities : []);
    activeItemIndex = 0;
    if (content.activity === 'read_aloud') {
      // Focus the first unrecorded sentence if returning partway through.
      const list = items();
      const firstPending = list.findIndex((_, idx) => !state.recorded[idx]);
      activeItemIndex = firstPending >= 0 ? firstPending : 0;
      void refreshSpeechPackStatus();
    }
    render();
  } else if (msg.type === 'settings_changed') {
    settings = readSettings(payload.settings ?? payload);
    if (!state.lang) lang = settings.ui_language;
    render();
  } else if (msg.type === 'capability_granted' && payload.name) {
    granted.add(payload.name);
  } else if (msg.type === 'capability_revoked' && payload.name) {
    granted.delete(payload.name);
    if (payload.name === 'microphone') stopRecording();
  } else if (msg.type === 'speech_pack_progress') {
    if (typeof payload.downloaded === 'number') speechPack.downloaded = payload.downloaded;
    if (typeof payload.total === 'number' && payload.total > 0) speechPack.total = payload.total;
    if (speechPack.downloading) updateSpeechPackProgressDom();
  } else if (msg.type === 'submit_ack') {
    // The awaited submit promise already carries the score; this only
    // covers a host that acks without resolving.
    if (!state.submitted && !submitting && typeof payload.score === 'number') onScored(payload.score);
  }
});

tts.load();
void alex.ready(['microphone', 'ml_inference']);
