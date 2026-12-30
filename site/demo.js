// The Alt key on the page. It really dictates: the first hold asks for the microphone and fetches the speech model.
const $ = id => document.getElementById(id);
const demo = $('demo'), words = $('words'), wave = $('wave'), key = $('key'), hint = $('hint');
const box = $('text');
const still = matchMedia('(prefers-reduced-motion:reduce)').matches;
const HOLD = 200, TAIL = 150, IDLE = 60_000, LONGEST = 60_000;
const READY = 'Hold Alt, or this key, and speak.';

let held = false, from = 0, frame = 0, timer = 0, loud = 0;

function draw(now) {
  const t = now - from;
  let path = '';
  for (let x = -44; x <= 44; x += 2) {
    const y = still ? 0 : Math.sin(x * .21 + t / 95) * Math.sin(x * .09 - t / 160) * 10 * loud * Math.cos(x / 88 * Math.PI);
    path += (path ? 'L' : 'M') + x + ' ' + y.toFixed(2);
  }
  wave.setAttribute('d', path);
  frame = requestAnimationFrame(draw);
}

function show(text) {
  words.textContent = text;
  box.scrollTop = box.scrollHeight;
}

function down() {
  if (held) return;
  clearTimeout(timer);
  held = true;
  menu.close();
  from = performance.now();
  demo.classList.add('on');
  voice.down();
  cancelAnimationFrame(frame);
  frame = requestAnimationFrame(draw);
}

function up(cancelled = false) {
  clearTimeout(timer);
  if (!held) return;
  held = false;
  cancelAnimationFrame(frame);
  demo.classList.remove('on');
  voice.up(cancelled || performance.now() - from < HOLD);
}

// Chinese, Japanese, Thai, Lao, Burmese and Khmer are written without spaces.
const SPACELESS = '[\\p{sc=Han}\\p{sc=Hiragana}\\p{sc=Katakana}\\p{sc=Thai}\\p{sc=Lao}\\p{sc=Myanmar}\\p{sc=Khmer}\\u3000-\\u303f\\uff00-\\uffef]';
const together = new RegExp(`${SPACELESS}\\n${SPACELESS}`, 'u');
const join = (before, text) => before + (!before || !text || together.test(`${before.slice(-1)}\n${text[0]}`) ? '' : ' ') + text;

const voice = {
  worker: null, pack: '', ready: false, part: 0, id: 0, before: '', microphone: null, context: null, idle: 0, limit: 0, tail: 0,
  async down() {
    clearTimeout(voice.idle);
    if (voice.tail) voice.finish();
    loud = 0;
    const id = ++voice.id;
    voice.limit = setTimeout(up, LONGEST);
    if (!voice.context) hint.textContent = 'Allow the microphone if your browser asks.';
    try {
      await openMicrophone();
    } catch (error) {
      if (id === voice.id) up(true);
      hint.textContent = refusal(error);
      return;
    }
    voice.load(menu.language);
    // Until the model is there, the worker keeps what it hears and catches up afterwards.
    if (held && id === voice.id) voice.worker.postMessage({ type: 'start', id, language: menu.language.code });
    voice.explain();
  },
  up(cancelled) {
    clearTimeout(voice.limit);
    voice.idle = setTimeout(closeMicrophone, IDLE);
    if (cancelled) {
      voice.id++; // ignores live words still on their way
      voice.worker?.postMessage({ type: 'cancel' });
      show(voice.before);
    } else {
      voice.tail = setTimeout(voice.finish, TAIL); // people let go during the last sound
    }
    if (!voice.context) return; // still asking for the microphone
    voice.explain();
    if (cancelled && voice.ready) hint.textContent = 'Keep holding while you speak.';
  },
  finish() {
    clearTimeout(voice.tail);
    voice.tail = 0;
    voice.worker?.postMessage({ type: 'stop' });
  },
  load({ pack, size }) {
    if (voice.worker && voice.pack === pack) return;
    voice.unload();
    voice.pack = pack;
    voice.worker = new Worker('speech/worker.js?3');
    voice.worker.onmessage = voice.reply;
    voice.worker.onerror = event => voice.failed(event.message);
    voice.worker.postMessage({ type: 'load', pack, size });
  },
  /** One language pack is kept at a time, so a phone does not run out of memory. */
  unload() {
    clearTimeout(voice.tail);
    voice.tail = 0;
    voice.worker?.terminate();
    voice.worker = null;
    voice.ready = false;
    voice.part = 0;
    voice.before = words.textContent; // a final text that was still on its way no longer comes
  },
  /** Fetches a newly chosen language at once, but only for visitors who have already started. */
  changed(language) {
    if (!voice.worker) return;
    voice.load(language);
    voice.explain();
  },
  explain() {
    if (!voice.ready) hint.textContent = `Getting ${menu.language.name} ready, ${Math.round(voice.part * 100)}%.`;
    else hint.textContent = held ? 'Listening. Let go when you are done.' : READY;
  },
  heard(samples) {
    if (!held && !voice.tail) return;
    const power = samples.reduce((sum, s) => sum + s * s, 0) / samples.length;
    loud += (Math.min(1, Math.sqrt(power) * 9) - loud) * .5;
    voice.worker?.postMessage({ type: 'audio', samples });
  },
  reply({ data }) {
    if (data.type === 'failed') return voice.failed(data.error);
    if (data.type === 'progress') voice.part = data.part;
    if (data.type === 'ready') voice.ready = true;
    if (data.type === 'progress' || data.type === 'ready') return voice.explain();
    // The final text counts even if the visitor is already speaking again.
    if (data.type === 'live' && data.id !== voice.id) return;
    const text = join(voice.before, data.text);
    show(text);
    if (data.type === 'final') {
      voice.before = text;
      if (!data.text) hint.textContent = 'No words heard. Try again, a little closer to the microphone.';
    }
  },
  failed(error) {
    console.error(error);
    up(true);
    voice.unload();
    closeMicrophone();
    hint.textContent = 'Speech could not start. Hold the key to try again. The app itself does not need a browser.';
  },
};

const menu = languageMenu({
  button: $('language'), panel: $('languages-menu'), search: $('find'), list: $('list'), nothing: $('nothing'),
  changed: language => voice.changed(language),
});

const refusal = error => error?.name === 'NotFoundError'
  ? 'No microphone was found.'
  : 'The microphone is blocked. Allow it for this page in your browser, then try again.';

function openMicrophone() {
  return voice.microphone ??= (async () => {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    const context = new AudioContext();
    await context.audioWorklet.addModule('speech/microphone.js');
    const node = new AudioWorkletNode(context, 'microphone');
    node.port.onmessage = ({ data }) => voice.heard(data);
    context.createMediaStreamSource(stream).connect(node);
    voice.context = context;
    wake();
    return { stream, context };
  })().catch(error => { voice.microphone = null; throw error; });
}

// Phones only let sound in once the finger has lifted, so this is tried again then.
const wake = () => { voice.context?.resume().catch(() => {}); };

async function closeMicrophone() {
  const open = voice.microphone;
  voice.microphone = voice.context = null;
  const { stream, context } = await open?.catch(() => null) ?? {};
  stream?.getTracks().forEach(track => track.stop());
  context?.close();
}

key.addEventListener('pointerdown', event => { key.setPointerCapture(event.pointerId); down(); });
for (const name of ['pointerup', 'pointercancel']) key.addEventListener(name, () => { up(); wake(); });
key.addEventListener('contextmenu', event => event.preventDefault());

// The real left Alt key, or Space on the drawn one. As in the app, any other key cancels: it was a shortcut.
const ours = event => event.code === 'AltLeft' || (event.target === key && ['Space', 'Enter'].includes(event.code));
addEventListener('keydown', event => {
  if (!ours(event)) return up(true);
  event.preventDefault(); // or the browser would open its menu
  if (event.repeat) return;
  // The first time, a short wait keeps Alt+Tab from asking for the microphone.
  if (event.target === key || voice.worker) down();
  else timer = setTimeout(down, HOLD);
});
addEventListener('keyup', event => {
  if (!ours(event)) return;
  event.preventDefault();
  up();
});
addEventListener('blur', () => up(true));
document.addEventListener('visibilitychange', () => {
  if (!document.hidden) return;
  up(true);
  closeMicrophone();
});
