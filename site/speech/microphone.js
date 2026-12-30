// Turns the microphone's sound into 16 kHz mono, in pieces of 80 ms.
registerProcessor('microphone', class extends AudioWorkletProcessor {
  piece = [];
  sum = 0;
  weight = 0;

  process([[channel]]) {
    const step = sampleRate / 16000;
    for (const sample of channel ?? []) {
      // Averages the samples that fall into each step; one on the border counts for both.
      const room = step - this.weight;
      this.sum += sample * Math.min(1, room);
      this.weight += 1;
      if (this.weight < step) continue;
      this.piece.push(this.sum / step);
      this.weight -= step;
      this.sum = sample * this.weight;
    }
    if (this.piece.length >= 1280) {
      this.port.postMessage(Float32Array.from(this.piece));
      this.piece = [];
    }
    return true;
  }
});
