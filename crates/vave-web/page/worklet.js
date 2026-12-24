// Runs the simulated device in the audio thread, which paces it.
const FRAMES = 128;
const PIXEL_BYTES = 240 * 240 * 4;
const REPORT_BLOCKS = 100;

class Interface extends AudioWorkletProcessor {
  constructor({ processorOptions: { bytes, volume } }) {
    super();
    const module = new WebAssembly.Module(bytes);
    this.device = new WebAssembly.Instance(module, {}).exports;
    this.device.start();
    this.device.set_volume(volume);
    this.blocks = 0;
    this.pictures = 0;
    this.lights = [0, 0];
    this.spare = [];
    this.port.onmessage = ({ data }) => this.take(data);
  }

  take(message) {
    const { device } = this;
    if (message.picture) this.spare.push(message.picture);
    else if (message.press !== undefined) device.press(message.press);
    else if (message.release !== undefined) device.release(message.release);
    else if (message.knob !== undefined) device.turn(message.knob, message.detents);
    else if (message.volume !== undefined) device.set_volume(message.volume);
  }

  process(_inputs, [output]) {
    const { device } = this;
    for (let start = 0; start + FRAMES <= output[0].length; start += FRAMES) {
      const address = device.render();
      output.forEach((channel, number) => {
        const place = address + 4 * FRAMES * Math.min(number, 1);
        channel.set(new Float32Array(device.memory.buffer, place, FRAMES), start);
      });
      this.blocks += 1;
    }
    this.show();
    if (this.blocks % REPORT_BLOCKS === 0) this.port.postMessage({ frames: this.blocks * FRAMES });
    return true;
  }

  show() {
    const { device } = this;
    const lights = [device.lights(0), device.lights(1)];
    if (lights.some((word, number) => word !== this.lights[number])) {
      this.lights = lights;
      this.port.postMessage({ lights });
    }
    const pictures = device.pictures();
    if (pictures === this.pictures) return;
    this.pictures = pictures;
    const picture = this.spare.pop() ?? new ArrayBuffer(PIXEL_BYTES);
    const pixels = new Uint8Array(device.memory.buffer, device.pixels(), PIXEL_BYTES);
    new Uint8Array(picture).set(pixels);
    this.port.postMessage({ picture }, [picture]);
  }
}

registerProcessor("interface", Interface);
