import { createRuntime } from "./runtime.js";

const listen = document.querySelector("#listen");
const status = document.querySelector("#soundStatus");
const canvas = document.querySelector("#resonance");
const ctx = canvas.getContext("2d");
const rate = 48000;
let audio;

function draw({x, y, z}) {
  const pixels = x.map((s, i) => 480 + 265 * (s + z[i] * .36));
  const rows = y.map((s, i) => 240 + 188 * (s - z[i] * .21));
  ctx.strokeStyle = "rgba(126,243,214,.085)";
  ctx.lineWidth = 1.4;
  for (let i = 0; i < x.length; i += 480) {
    ctx.beginPath();
    for (let j = i; j <= Math.min(i + 480, x.length - 1); j++) ctx.lineTo(pixels[j], rows[j]);
    ctx.stroke();
  }
  const still = ctx.getImageData(0, 0, canvas.width, canvas.height);
  return index => {
    ctx.putImageData(still, 0, 0);
    if (index < 0 || index >= x.length) return;
    ctx.beginPath();
    ctx.arc(pixels[index], rows[index], 8, 0, Math.PI * 2);
    ctx.fillStyle = "#ffcc83";
    ctx.fill();
  };
}

async function init() {
  const runtime = await createRuntime();
  const response = await fetch("/resonance.holo");
  if (!response.ok) throw Error("Program unavailable");
  runtime.load(await response.text());
  const output = runtime.frame(0);
  runtime.dispose();
  const mark = draw(output);
  listen.disabled = false;
  listen.onclick = async () => {
    listen.disabled = true;
    try {
      audio ??= new AudioContext();
      await audio.resume();
      const source = audio.createBufferSource();
      source.buffer = audio.createBuffer(1, output.audio.length, rate);
      source.buffer.copyToChannel(Float32Array.from(output.audio), 0);
      const gain = audio.createGain();
      gain.gain.value = .28;
      source.connect(gain).connect(audio.destination);
      const start = audio.currentTime;
      source.start(start);
      status.textContent = "Playing · 48,000 samples";
      let frame;
      function tick() {
        mark(Math.floor((audio.currentTime - start) * rate));
        frame = requestAnimationFrame(tick);
      }
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches) tick();
      source.onended = () => {
        cancelAnimationFrame(frame);
        mark(-1);
        listen.disabled = false;
        status.textContent = "Playback complete";
      };
    } catch {
      listen.disabled = false;
      status.textContent = "Audio unavailable in this browser.";
    }
  };
}
init().catch(() => {status.textContent = "Could not load the sound program.";});
