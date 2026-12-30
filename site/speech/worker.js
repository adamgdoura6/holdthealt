// Runs tinyasr in the browser. Audio goes in, text comes out, and nothing is sent anywhere.
// in:  {type:'load', pack, size} | {type:'start', id, language} | {type:'audio', samples} | {type:'stop'} | {type:'cancel'}
// out: {type:'progress', part} | {type:'ready'} | {type:'live'|'final', id, text} | {type:'failed', error}
const RATE = 16000, BEAM = 4;
let asr, models = 0, loading, current = null;

const bytes = () => new Uint8Array(asr.memory.buffer);

function read(at) {
  const all = bytes();
  let end = at;
  while (all[end]) end++;
  return new TextDecoder().decode(all.slice(at, end));
}

/** Lends tinyasr a copy of `data` while `use` runs. */
function lend(data, use) {
  const at = asr.tinyasr_alloc(data.byteLength);
  bytes().set(new Uint8Array(data.buffer, data.byteOffset, data.byteLength), at);
  try { return use(at); } finally { asr.tinyasr_dealloc(at, data.byteLength); }
}

/** Runs `make(errorBuffer, size)`, which returns 0 when it fails. */
function made(make) {
  return lend(new Uint8Array(512), error => {
    const result = make(error, 512);
    if (!result) throw new Error(read(error) || 'tinyasr failed');
    return result;
  });
}

const text = string => new TextEncoder().encode(string + '\0');

async function unpacked(file, progress = () => {}) {
  const response = await fetch(file);
  if (!response.ok) throw new Error(`${file}: ${response.status}`);
  let received = 0;
  const counted = response.body.pipeThrough(new TransformStream({
    transform(part, out) { progress(received += part.length); out.enqueue(part); },
  }));
  return new Uint8Array(await new Response(counted.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer());
}

async function engine() {
  const imports = { env: { now: () => performance.now() / 1000 } };
  // The relaxed build is faster, where the browser has it.
  for (const file of ['tinyasr-relaxed.wasm', 'tinyasr.wasm']) {
    const code = await (await fetch(file)).arrayBuffer();
    if (WebAssembly.validate(code)) return (await WebAssembly.instantiate(code, imports)).instance.exports;
  }
  throw new Error('This browser is too old');
}

async function load({ pack, size }) {
  const [exports, vad, model] = await Promise.all([
    engine(),
    unpacked('silero-vad.bin'),
    unpacked(pack, received => postMessage({ type: 'progress', part: Math.min(1, received / size) })),
  ]);
  asr = exports;
  models = lend(model, p => lend(vad, v => made((e, n) => asr.tinyasr_load(p, model.length, v, vad.length, e, n))));
}

function append(words, to = '') {
  for (const word of words) {
    const plain = word.text.trim();
    if (plain) to += (to && !word.join ? ' ' : '') + plain;
  }
  return to;
}

function start({ id, language }) {
  cancel();
  const session = lend(text(language), l =>
    made((e, n) => asr.tinyasr_session_new(models, l, asr.tinyasr_clock(), 0, 1, e, n)));
  current = { id, language, session, heard: [], waiting: [], done: '', timer: 0 };
}

function cancel() {
  if (!current) return;
  clearTimeout(current.timer);
  asr.tinyasr_session_free(current.session);
  current = null;
}

/** Live words. Takes all the audio that has piled up, so a slow computer falls behind less. */
function listen() {
  const now = current;
  now.timer = 0;
  const samples = joined(now.waiting);
  now.waiting = [];
  const events = JSON.parse(read(lend(samples, p => asr.tinyasr_session_push(now.session, p, samples.length))));
  for (const event of events) {
    if (event.type === 'commit') now.done = append(event.words, now.done);
    if (event.type === 'commit') postMessage({ type: 'live', id: now.id, text: now.done });
    if (event.type === 'partial') {
      postMessage({ type: 'live', id: now.id, text: append([...event.open, ...event.tail], now.done) });
    }
  }
}

function joined(parts) {
  const all = new Float32Array(parts.reduce((sum, part) => sum + part.length, 0));
  let at = 0;
  for (const part of parts) { all.set(part, at); at += part.length; }
  return all;
}

/** The whole recording again, with full context. */
function stop() {
  const { id, language, heard } = current;
  cancel();
  // A little silence around it helps with short recordings and gives the last sentence its full stop.
  const samples = joined([new Float32Array(RATE * 0.3), ...heard, new Float32Array(RATE * 0.6)]);
  const file = lend(text(language), l => made((e, n) => asr.tinyasr_file_new(models, l, BEAM, e, n)));
  lend(samples, p => asr.tinyasr_file_push(file, p, samples.length));
  asr.tinyasr_file_finish(file);
  let result = '';
  for (let words; (words = asr.tinyasr_file_next(file)); ) result = append(JSON.parse(read(words)), result);
  asr.tinyasr_file_free(file);
  // tinyasr ends every text with a Latin full stop, even after another script's own, and in Thai and Lao, which use none.
  result = result.replace(/([。？！؟۔։।॥။។៕\u0e00-\u0eff])\.+$/u, '$1');
  postMessage({ type: 'final', id, text: result });
}

onmessage = async ({ data }) => {
  try {
    if (data.type === 'load') loading = load(data).then(() => postMessage({ type: 'ready' }));
    await loading; // sound that arrives meanwhile waits here, in order
    if (data.type === 'start') start(data);
    if (data.type === 'cancel') cancel();
    if (data.type === 'stop' && current) stop();
    if (data.type === 'audio' && current) {
      current.heard.push(data.samples);
      current.waiting.push(data.samples);
      current.timer ||= setTimeout(listen);
    }
  } catch (error) {
    current = null;
    postMessage({ type: 'failed', error: String(error?.message ?? error) });
  }
};
