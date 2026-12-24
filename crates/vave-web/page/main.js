const SIZE = 240;
const SAMPLE_RATE = 44_100;
const KEYS = 27;
const DETENT_PIXELS = 9;
const WHEEL_PIXELS = 40;
const MASTER = "MASTER";

const BUTTONS = ["OCT-", "OCT+", "FX", "SEL", "ENV", "LFO", "EDIT", "GLO", "HOME", "SAVE", "ARP", "SEQ", "PLAY", "REC"];
const KNOBS = ["SELECT", "PRESETS", "ALGORITHM", "KNOB 1", "KNOB 2", "KNOB 3", "KNOB 4"];
// Each half has its white keys, and its black keys with the white key on their left.
const LOWER = { white: [0, 2, 4, 6, 7, 9, 11, 12], black: [[1, 0], [3, 1], [5, 2], [8, 4], [10, 5], [13, 7]] };
const UPPER = { white: [14, 16, 18, 19, 21, 23, 24, 26], black: [[15, 0], [17, 1], [20, 3], [22, 4], [25, 6]] };
const NOTES = ["F", "F sharp", "G", "G sharp", "A", "A sharp", "B", "C", "C sharp", "D", "D sharp", "E"];

const button = (name) => KEYS + BUTTONS.indexOf(name);
const COMPUTER_KEYS = {
  KeyZ: 0, KeyS: 1, KeyX: 2, KeyD: 3, KeyC: 4, KeyF: 5, KeyV: 6, KeyB: 7, KeyH: 8, KeyN: 9, KeyJ: 10, KeyM: 11,
  Comma: 12, KeyL: 13, KeyQ: 14, Digit2: 15, KeyW: 16, Digit3: 17, KeyE: 18, KeyR: 19, Digit5: 20, KeyT: 21,
  Digit6: 22, KeyY: 23, KeyU: 24, Digit8: 25, KeyI: 26,
  Space: button("PLAY"), Enter: button("EDIT"), Escape: button("HOME"),
  KeyP: button("SEQ"), PageDown: button("OCT-"), PageUp: button("OCT+"),
};
const COMPUTER_KNOBS = { ArrowLeft: ["SELECT", -1], ArrowRight: ["SELECT", 1] };

const find = (id) => document.getElementById(id);
const revision = new URL(import.meta.url).search;
const statusLine = find("status");
const holdButton = find("hold");
const startButton = find("start");

let context = null;
let port = null;
let volume = 0.8;
let isHoldArmed = false;

const send = (message) => port?.postMessage(message);

// What holds each control down: pointers, keys of the computer, and the latch.
const holders = new Map();
const elements = new Map();
const LATCH = "latch";

const isRunning = () => port !== null && context.state === "running";

function press(control, holder) {
  const present = holders.get(control) ?? new Set();
  holders.set(control, present);
  if (present.size === 0) send({ press: control });
  present.add(holder);
  mark(control);
}

function release(control, holder) {
  const present = holders.get(control);
  if (!present?.delete(holder)) return;
  if (present.size === 0) send({ release: control });
  mark(control);
}

function mark(control) {
  const present = holders.get(control);
  const { classList } = elements.get(control);
  classList.toggle("down", present.size > 0);
  classList.toggle("latched", present.has(LATCH));
  elements.get(control).setAttribute("aria-pressed", String(present.size > 0));
}

function releaseAll(isIncluded) {
  for (const [control, present] of holders) {
    for (const holder of [...present].filter(isIncluded)) release(control, holder);
  }
}

function armHold(isArmed) {
  isHoldArmed = isArmed;
  holdButton.setAttribute("aria-pressed", String(isArmed));
}

// Puts the latch on a control or takes it off, if this press is meant for that.
function latch(control, isWanted) {
  if (holders.get(control)?.has(LATCH)) {
    release(control, LATCH);
    return true;
  }
  if (!isHoldArmed && !isWanted) return false;
  armHold(false);
  press(control, LATCH);
  return true;
}

function addControl(parent, control, name, className) {
  const element = document.createElement("button");
  element.type = "button";
  element.className = className;
  element.setAttribute("aria-label", name);
  elements.set(control, element);
  element.addEventListener("pointerdown", (event) => {
    event.preventDefault();
    if (!isRunning() || latch(control, event.shiftKey)) return;
    element.setPointerCapture(event.pointerId);
    press(control, event.pointerId);
  });
  for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
    element.addEventListener(type, (event) => release(control, event.pointerId));
  }
  // Space, Enter, and a screen reader click without a pointer.
  element.addEventListener("click", (event) => {
    if (event.detail !== 0 || event.pointerType || !isRunning() || latch(control, event.shiftKey)) return;
    press(control, "click");
    setTimeout(() => release(control, "click"), 60);
  });
  parent.append(element);
  return element;
}

function addHalf(parent, half) {
  half.black.forEach(([key, left]) => {
    const element = addControl(parent, key, `${NOTES[key % 12]}, key ${key + 1}`, "key black");
    element.classList.add(`after-${left}`);
  });
  half.white.forEach((key) => addControl(parent, key, `${NOTES[key % 12]}, key ${key + 1}`, "key white"));
}

function addButton(parent, name) {
  addControl(parent, button(name), name, "button").textContent = name;
}

const knobs = new Map();

function turn(name, detents) {
  const knob = knobs.get(name);
  if (!isRunning() || detents === 0) return;
  if (name === MASTER) {
    volume = Math.min(1, Math.max(0, volume + detents / 40));
    send({ volume });
  } else {
    send({ knob: KNOBS.indexOf(name), detents: Math.min(127, Math.max(-128, detents)) });
    knob.angle += detents * 15;
  }
  showKnob(name);
}

function showKnob(name) {
  const { element, angle } = knobs.get(name);
  element.style.setProperty("--angle", `${name === MASTER ? volume * 270 - 135 : angle}deg`);
  if (name === MASTER) element.setAttribute("aria-valuenow", String(Math.round(volume * 100)));
}

function addKnob(parent, name) {
  const element = document.createElement("div");
  element.className = "knob";
  element.tabIndex = 0;
  element.role = name === MASTER ? "slider" : "spinbutton";
  element.setAttribute("aria-label", name);
  const dial = document.createElement("span");
  dial.className = "dial";
  const label = document.createElement("span");
  label.className = "label";
  label.textContent = name.replace("KNOB ", "");
  element.append(dial, label);
  knobs.set(name, { element, angle: 0 });

  const drags = new Map();
  element.addEventListener("pointerdown", (event) => {
    event.preventDefault();
    element.focus({ preventScroll: true });
    element.setPointerCapture(event.pointerId);
    drags.set(event.pointerId, event.clientY);
    element.classList.add("down");
  });
  element.addEventListener("pointermove", (event) => {
    const from = drags.get(event.pointerId);
    if (from === undefined) return;
    const detents = Math.trunc((from - event.clientY) / DETENT_PIXELS);
    if (detents === 0) return;
    drags.set(event.pointerId, from - detents * DETENT_PIXELS);
    turn(name, detents);
  });
  for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
    element.addEventListener(type, (event) => {
      drags.delete(event.pointerId);
      element.classList.toggle("down", drags.size > 0);
    });
  }
  let rolled = 0;
  element.addEventListener("wheel", (event) => {
    event.preventDefault();
    // Lines and pages count as one detent each. With Shift, some browsers scroll sideways.
    const distance = event.deltaY || event.deltaX;
    rolled += event.deltaMode === 0 ? distance / WHEEL_PIXELS : Math.sign(distance);
    const detents = Math.trunc(rolled);
    rolled -= detents;
    turn(name, -detents);
  }, { passive: false });
  parent.append(element);
  showKnob(name);
}

function takeKey(event) {
  if (!isRunning() || event.ctrlKey || event.metaKey || event.altKey) return;
  const focused = [...knobs].find(([, knob]) => knob.element === document.activeElement);
  const step = { ArrowUp: 1, ArrowDown: -1 }[event.code];
  if (focused && step) {
    event.preventDefault();
    turn(focused[0], step);
    return;
  }
  const knob = COMPUTER_KNOBS[event.code];
  if (knob) {
    event.preventDefault();
    turn(...knob);
    return;
  }
  const control = COMPUTER_KEYS[event.code];
  const isForFocus = event.code === "Space" || event.code === "Enter";
  if (control === undefined || (isForFocus && document.activeElement?.closest("a, button"))) return;
  event.preventDefault();
  if (!event.repeat) press(control, event.code);
}

const screen = find("screen");
const paper = screen.getContext("2d");
const small = document.createElement("canvas");
small.width = small.height = SIZE;
const smallPaper = small.getContext("2d");

// The picture grows by a whole factor with sharp pixels, and the browser then shrinks it
// smoothly to its place, so its edges are neither jagged nor blurred.
function fitScreen() {
  const wanted = screen.clientWidth * window.devicePixelRatio;
  const side = SIZE * Math.min(8, Math.max(1, Math.ceil(wanted / SIZE)));
  if (screen.width !== side) screen.width = screen.height = side;
  paper.imageSmoothingEnabled = false;
  paper.drawImage(small, 0, 0, side, side);
}

function showPicture(picture) {
  smallPaper.putImageData(new ImageData(new Uint8ClampedArray(picture), SIZE, SIZE), 0, 0);
  paper.drawImage(small, 0, 0, screen.width, screen.height);
}

function showLights(words) {
  for (const [control, element] of elements) {
    element.classList.toggle("lit", ((words[control >> 5] >>> (control & 31)) & 1) === 1);
  }
}

// Compares the rendered sound with the clock, every two seconds.
const READY = "A simulation, not firmware.";
const START = "Start";
const speed = { frames: 0, since: null };

function takeFrames(frames) {
  const now = performance.now();
  if (speed.since === null || context.state !== "running") {
    Object.assign(speed, { frames, since: now });
    return;
  }
  const elapsed = now - speed.since;
  if (elapsed < 2_000) return;
  const share = ((frames - speed.frames) * 1_000) / (SAMPLE_RATE * elapsed);
  Object.assign(speed, { frames, since: now });
  const isSlow = share < 0.97;
  statusLine.classList.toggle("warning", isSlow);
  statusLine.textContent = isSlow
    ? `The simulation runs at ${Math.round(share * 100)} % of its speed, so the sound breaks up.`
    : READY;
}

function takeMessage({ data }) {
  if (data.picture) {
    showPicture(data.picture);
    port.postMessage({ picture: data.picture }, [data.picture]);
  } else if (data.lights) {
    showLights(data.lights);
  } else {
    takeFrames(data.frames);
  }
}

function fail(reason) {
  port = null;
  statusLine.classList.add("warning");
  statusLine.textContent = `The simulation cannot run: ${reason}`;
}

// A telephone call stops the sound while the page still shows, for example.
function showSound() {
  speed.since = null;
  if (document.hidden || !port) return;
  const isPaused = context.state !== "running";
  if (isPaused) releaseAll(() => true);
  statusLine.classList.toggle("warning", isPaused);
  statusLine.textContent = isPaused ? "The sound is paused. Tap to go on." : READY;
}

function resume() {
  if (port && context.state !== "running") context.resume().catch(() => {});
}

function showStart() {
  startButton.classList.remove("loading", "fetching");
  startButton.textContent = "Start";
  startButton.disabled = false;
}

async function start() {
  startButton.disabled = true;
  startButton.classList.add("fetching");
  startButton.textContent = "Loading";
  // Without it, the silent switch of an iPhone mutes the page.
  if (navigator.audioSession) navigator.audioSession.type = "playback";
  try {
    context = new AudioContext({ sampleRate: SAMPLE_RATE, latencyHint: "interactive" });
    if (!context.audioWorklet) throw new Error("this browser has no audio worklet");
    const [response] = await Promise.all([
      fetch(`vave_web.wasm${revision}`),
      context.audioWorklet.addModule(`worklet.js${revision}`),
      context.resume(),
    ]);
    if (!response.ok) throw new Error(`the server answers ${response.status}`);
    const node = new AudioWorkletNode(context, "interface", {
      numberOfInputs: 0,
      outputChannelCount: [2],
      processorOptions: { bytes: await response.arrayBuffer(), volume },
    });
    node.onprocessorerror = () => fail("it stopped with an error. Reload the page.");
    node.connect(context.destination);
    port = node.port;
    port.onmessage = takeMessage;
    startButton.hidden = true;
    context.addEventListener("statechange", showSound);
    showSound();
  } catch (error) {
    showStart();
    fail(error.message);
  }
}

addHalf(find("lower-keys"), LOWER);
addHalf(find("upper-keys"), UPPER);
["OCT-", "OCT+"].forEach((name) => addButton(find("octaves"), name));
BUTTONS.slice(2).forEach((name) => addButton(find("buttons"), name));
[MASTER, "SELECT", "PRESETS", "ALGORITHM"].forEach((name) => addKnob(find("left-knobs"), name));
KNOBS.slice(3).forEach((name) => addKnob(find("right-knobs"), name));

startButton.addEventListener("click", start);
// The focus stays where it is, so that Space and Enter still play after a click.
holdButton.addEventListener("pointerdown", (event) => event.preventDefault());
holdButton.addEventListener("click", () => armHold(!isHoldArmed));
window.addEventListener("keydown", takeKey);
window.addEventListener("keyup", ({ code }) => {
  if (code in COMPUTER_KEYS) release(COMPUTER_KEYS[code], code);
});
// Browsers let the end of a touch start sound, and the start of a click.
for (const type of ["pointerdown", "pointerup", "keydown"]) window.addEventListener(type, resume, { capture: true });
window.addEventListener("blur", () => releaseAll((holder) => holder !== LATCH));
document.addEventListener("visibilitychange", () => {
  if (!context) return;
  speed.since = null;
  if (document.hidden) {
    releaseAll(() => true);
    context.suspend();
  } else {
    context.resume().catch(() => {});
    // Without this, a system that keeps the sound paused would not say so.
    setTimeout(showSound, 500);
  }
});
find("device").addEventListener("contextmenu", (event) => event.preventDefault());
// Whoever has zoomed in can always zoom out again, even with only controls in view.
window.visualViewport?.addEventListener("resize", () => {
  document.documentElement.classList.toggle("zoomed", window.visualViewport.scale > 1.01);
});
new ResizeObserver(fitScreen).observe(screen);

showStart();
statusLine.textContent = `${READY} Start turns the sound on.`;
