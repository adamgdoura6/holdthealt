// The Alt key on the page. Plays a sample until the visitor turns their microphone on, then really dictates.
const $ = id => document.getElementById(id);
const demo = $('demo'), words = $('words'), wave = $('wave'), key = $('key'), hint = $('hint');
const box = $('text'), turnOn = $('try'), language = $('language');
const still = matchMedia('(prefers-reduced-motion:reduce)').matches;
const HOLD = 200, TAIL = 150, IDLE = 60_000, LONGEST = 60_000;
const LINES = [
  'Hi Sam, thanks for the notes. I will send the new draft on Thursday morning.',
  'Bonjour, est-ce que la réunion est toujours prévue pour demain matin ?',
  'Дякую за лист. Я відповім вам сьогодні ввечері.',
];

let held = false, from = 0, frame = 0, timer = 0, loud = 0;

function draw(now) {
  const t = now - from;
  let path = '';
  for (let x = -44; x <= 44; x += 2) {
    const y = still ? 0 : Math.sin(x * .21 + t / 95) * Math.sin(x * .09 - t / 160) * 10 * loud * Math.cos(x / 88 * Math.PI);
    path += (path ? 'L' : 'M') + x + ' ' + y.toFixed(2);
  }
  wave.setAttribute('d', path);
  mode.tick?.(t);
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
  from = performance.now();
  demo.classList.add('on');
  mode.down();
  cancelAnimationFrame(frame);
  frame = requestAnimationFrame(draw);
}

function up(cancelled = false) {
  if (!held) return;
  held = false;
  cancelAnimationFrame(frame);
  demo.classList.remove('on');
  mode.up(cancelled || performance.now() - from < HOLD);
}

const sample = {
  turn: 0,
  said: t => LINES[sample.turn].split(' ').slice(0, Math.max(0, Math.floor((t - 250) / 260))).join(' '),
  tick(t) {
    loud = .35 + .65 * Math.abs(Math.sin(t / 190) * Math.sin(t / 430));
    show(sample.said(t));
  },
  down() {},
  up() {
    const said = sample.said(performance.now() - from);
    if (!said) return show('Hold it a little longer.');
    show(/[.?!]$/.test(said) ? said : said.replace(/,$/, '') + '.');
    sample.turn = (sample.turn + 1) % LINES.length;
  },
};

const voice = {
  worker: null, id: 0, before: '', microphone: null, idle: 0, limit: 0, tail: 0,
  async down() {
    clearTimeout(voice.idle);
    if (voice.tail) voice.finish();
    loud = 0;
    const id = ++voice.id;
    voice.worker.postMessage({ type: 'start', id, language: language.value });
    hint.textContent = 'Listening. Let go when you are done.';
    voice.limit = setTimeout(up, LONGEST);
    try {
      await openMicrophone();
    } catch (error) {
      if (id === voice.id) up(true);
      hint.textContent = refusal(error);
    }
  },
  up(cancelled) {
    clearTimeout(voice.limit);
    voice.idle = setTimeout(closeMicrophone, IDLE);
    if (cancelled) {
      voice.id++; // ignores live words still on their way
      voice.worker.postMessage({ type: 'cancel' });
      show(voice.before);
    } else {
      voice.tail = setTimeout(voice.finish, TAIL); // people let go during the last sound
    }
    hint.textContent = cancelled ? 'Keep holding while you speak.' : 'Hold Alt, or this key, and speak.';
  },
  finish() {
    clearTimeout(voice.tail);
    voice.tail = 0;
    voice.worker?.postMessage({ type: 'stop' });
  },
  heard(samples) {
    if (!held && !voice.tail) return;
    const power = samples.reduce((sum, s) => sum + s * s, 0) / samples.length;
    loud += (Math.min(1, Math.sqrt(power) * 9) - loud) * .5;
    voice.worker.postMessage({ type: 'audio', samples });
  },
  reply({ data }) {
    if (data.type === 'progress') turnOn.textContent = `Getting ready, ${Math.round(data.part * 100)}%`;
    if (data.type === 'ready') voice.ready();
    if (data.type === 'failed') voice.failed(data.error);
    // The final text counts even if the visitor is already speaking again.
    if (data.type !== 'final' && (data.type !== 'live' || data.id !== voice.id)) return;
    const text = data.text && voice.before ? `${voice.before} ${data.text}` : data.text || voice.before;
    show(text);
    if (data.type === 'final') {
      voice.before = text;
      if (!data.text) hint.textContent = 'No words heard. Try again, a little closer to the microphone.';
    }
  },
  ready() {
    up();
    mode = voice;
    turnOn.hidden = true;
    $('choose').hidden = false;
    show('');
    hint.textContent = 'Ready. Hold Alt, or this key, and speak.';
    voice.idle = setTimeout(closeMicrophone, IDLE);
  },
  failed(error) {
    console.error(error);
    up(true);
    mode = sample;
    voice.worker.terminate();
    voice.worker = null;
    closeMicrophone();
    turnOn.hidden = false;
    turnOn.disabled = false;
    turnOn.textContent = 'Try again';
    $('choose').hidden = true;
    hint.textContent = 'Speech could not start in this browser. The app itself does not need one.';
  },
};
let mode = sample;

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
    await context.resume();
    return { stream, context };
  })().catch(error => { voice.microphone = null; throw error; });
}

async function closeMicrophone() {
  const open = voice.microphone;
  voice.microphone = null;
  const { stream, context } = await open?.catch(() => null) ?? {};
  stream?.getTracks().forEach(track => track.stop());
  context?.close();
}

turnOn.addEventListener('click', async () => {
  turnOn.disabled = true;
  try {
    await openMicrophone();
  } catch (error) {
    turnOn.disabled = false;
    hint.textContent = refusal(error);
    return;
  }
  turnOn.textContent = 'Getting ready';
  voice.worker ??= new Worker('speech/worker.js');
  voice.worker.onmessage = voice.reply;
  voice.worker.onerror = event => voice.failed(event.message);
  voice.worker.postMessage({ type: 'load' });
});

key.addEventListener('pointerdown', event => { key.setPointerCapture(event.pointerId); down(); });
for (const name of ['pointerup', 'pointercancel']) key.addEventListener(name, () => up());
key.addEventListener('contextmenu', event => event.preventDefault());

// The real left Alt key, or Space on the drawn one. As in the app, any other key cancels: it was a shortcut.
const ours = event => event.code === 'AltLeft' || (event.target === key && ['Space', 'Enter'].includes(event.code));
addEventListener('keydown', event => {
  if (!ours(event)) return up(true);
  event.preventDefault(); // or the browser would open its menu
  if (!event.repeat) down();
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

if (!still) timer = setTimeout(() => { down(); timer = setTimeout(up, 4600); }, 900);
