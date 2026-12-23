// The first launch: calculations fly in, solve themselves, and are drawn into
// the icon, which answers with a burst of digits and shows the slogan.
//
// One clock drives everything, so a click or a key can jump to the end.

import icon256 from "./welcome.png";
import { el, icon } from "./dom.ts";
import { animate, isReduced } from "./motion.ts";
import { t } from "./strings.ts";

const TAU = Math.PI * 2;
/** When each part starts and how long it takes, in milliseconds. */
const FLY = { at: 150, step: 55, length: 640 };
const SOLVE = { after: 420, length: 260 };
const DRAW_IN = { at: 1780, step: 38, length: 560 };
const BURST = 2760;
const GROW = 900;
const WORDS = { at: BURST + 380, step: 110, length: 460 };
const MATH = { at: WORDS.at + 3 * WORDS.step, step: 70, spin: 260 };
const BUTTON = { at: BURST + 980, length: 340 };
const END = BUTTON.at + BUTTON.length;
const CLOSE = 520;

/** The icon is smaller until the burst. */
const SMALL = 0.6;

const part = (now: number, at: number, length: number) => Math.min(Math.max((now - at) / length, 0), 1);
const mix = (from: number, to: number, p: number) => from + (to - from) * p;
const out = (p: number) => 1 - (1 - p) ** 3;
const inOut = (p: number) => p * p * (3 - 2 * p);
/** Goes a little too far, then settles. */
const spring = (p: number) => (p >= 1 ? 1 : 1 - Math.exp(-6.5 * p) * Math.cos(9 * p));

const roles = { n: "numbers", o: "operators", u: "units", m: "money", s: "specifiers" } as const;
type Role = keyof typeof roles;

/** The first letter of a token names its color. */
const calc = (x: number, y: number, depth: number, ...tokens: string[]) => {
  const answer = tokens.findIndex((token) => /[=→]/.test(token)) + 1;
  return { x, y, depth, answer, tokens: tokens.map((token) => ({ role: token[0] as Role, text: token.slice(1) })) };
};

/** Places are parts of the room around the icon; a larger depth is closer. */
const calculations = [
  calc(-0.66, -0.92, 0.92, "n128", "o × ", "n4", "o = ", "n512"),
  calc(0.6, 0.03, 1.06, "o√", "n144", "o = ", "n12"),
  calc(0.02, 0.94, 1, "n2", "uh ", "n15", "um", "o + ", "n45", "um", "o = ", "n3", "uh"),
  calc(-0.97, -0.44, 1.12, "n18", "u%", "s of ", "n240", "o = ", "n43.2"),
  calc(0.68, -0.9, 1.04, "m$", "n42", "o + ", "m$", "n18", "o = ", "m$", "n60"),
  calc(-0.62, 0.56, 1.16, "n12", "u kg", "o ÷ ", "n3", "o = ", "n4", "u kg"),
  calc(0.98, 0.38, 1.14, "n72", "u °F", "o → ", "n22.2", "u °C"),
  calc(0, -0.98, 0.82, "n2", "o^", "n10", "o = ", "n1024"),
  calc(-0.56, -0.12, 0.86, "n9", "u ft", "o → ", "n2.74", "u m"),
  calc(0.97, -0.42, 0.9, "n20", "u%", "s off ", "m$", "n80", "o = ", "m$", "n64"),
  calc(-0.98, 0.16, 0.96, "n3.5", "u km", "o → ", "n3500", "u m"),
  calc(0.66, 0.82, 0.88, "n90", "u min", "o → ", "n1.5", "u h"),
];

const glyphs = [..."0123456789+−×÷=%√π$€"];
/** A number from 0 to 1 that only looks random, so the burst is always the same. */
const noise = (seed: number) => {
  const value = Math.sin(seed * 12.9898) * 43758.5453;
  return value - Math.floor(value);
};
const particles = Array.from({ length: 96 }, (_, i) => {
  const closeness = noise(i + 0.7) ** 2;
  return {
    glyph: glyphs[i % glyphs.length]!,
    role: (["n", "o", "u", "m", "s"] as const)[i % 5]!,
    angle: ((i + noise(i + 0.1)) / 96) * TAU * 7,
    distance: mix(130, 620, noise(i + 0.3)) * mix(0.8, 1.25, closeness),
    size: mix(10, 40, closeness),
    turn: mix(-3, 3, noise(i + 0.5)),
  };
});
const streaks = Array.from({ length: 34 }, (_, i) => ({
  angle: ((i + 0.8 * noise(i + 0.2)) / 34) * TAU,
  reach: mix(170, 470, noise(i + 0.4)),
  length: mix(20, 90, noise(i + 0.6)),
  width: mix(0.8, 2.4, noise(i + 0.8)),
  delay: 90 * noise(i + 0.9),
}));

export function showWelcome(started: () => void, closed: () => void) {
  const canvas = el("canvas", { class: "welcome-field", "aria-hidden": "true" });
  const image = el("div", { class: "welcome-icon" }, el("img", { src: icon256, alt: "" }));
  const words = ["Think", "freely.", "We’ll do the", "math."].map((word) => el("span", {}, word));
  const math = words[3]!;
  const slogan = el("p", {
    class: "welcome-slogan", role: "heading", "aria-level": "1", "aria-label": "Think freely. We’ll do the math.",
  }, words[0], " ", words[1], el("br"), words[2], " ", math);
  const button = el("button", { class: "button primary welcome-start", onclick: close },
    el("span", {}, t("welcomeGetStarted")), icon("arrowRight"));
  const overlay = el("div", {
    class: "welcome", role: "dialog", "aria-modal": "true", "aria-label": "Numlex", tabindex: "-1",
    onpointerdown: () => { now = END; },
  }, canvas, image, slogan, button);

  let now = isReduced.matches ? END : 0;
  let last = 0;
  let isDone = false;
  document.body.append(overlay);
  overlay.focus();
  window.addEventListener("keydown", onKey, true);
  const brush = canvas.getContext("2d");
  const look = getComputedStyle(document.documentElement);
  const color = Object.fromEntries(
    Object.entries(roles).map(([key, name]) => [key, look.getPropertyValue(`--${name}`).trim()]),
  ) as Record<Role, string>;
  const ink = look.getPropertyValue("--text").trim();
  const family = look.getPropertyValue("--font-family").trim() || "system-ui, sans-serif";
  if (now === END) finish();
  else {
    draw();
    requestAnimationFrame(tick);
  }

  function tick(time: number) {
    if (isDone) return;
    // A slow start must not skip the first part.
    now += last ? Math.min(time - last, 50) : 0;
    last = time;
    if (now >= END) return finish();
    draw();
    requestAnimationFrame(tick);
  }

  function finish() {
    isDone = true;
    canvas.remove();
    math.textContent = "math.";
    for (const element of [image, button, ...words]) element.removeAttribute("style");
    button.focus();
  }

  /** Nothing typed here may reach the sheet behind. */
  function onKey(event: KeyboardEvent) {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const isPress = event.key === "Enter" || event.key === " ";
    if (isDone && isPress && !event.repeat) return;
    event.preventDefault();
    event.stopPropagation();
    if (!isDone && !event.repeat) now = END;
  }

  function close() {
    window.removeEventListener("keydown", onKey, true);
    started();
    const { left, top, width, height } = image.getBoundingClientRect();
    const [x, y] = [left + width / 2, top + height / 2];
    const reach = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
    const circle = (radius: number) => ({ clipPath: `circle(${radius}px at ${x}px ${y}px)` });
    overlay.classList.add("closing");
    const easing = "cubic-bezier(0.6, 0, 0.2, 1)";
    animate(image, [{ transform: "none" }, { transform: "scale(0.3)" }], CLOSE, easing);
    const closing = animate(overlay, [circle(reach), circle(0)], CLOSE, easing);
    const end = () => {
      overlay.remove();
      closed();
    };
    if (!closing) return end();
    // Animations stand still in a hidden window, and this must not stay open.
    overlay.style.clipPath = "circle(0px)";
    setTimeout(end, CLOSE);
  }

  function draw() {
    const [width, height] = [overlay.clientWidth, overlay.clientHeight];
    // Before the burst the icon stands in the middle of the window.
    const settled = spring(part(now, BURST, GROW));
    const lift = height / 2 - (image.offsetTop + image.offsetHeight / 2);
    const rise = inOut(part(now, BURST, GROW * 0.6));
    const shift = mix(lift, 0, rise);
    drawIcon(shift, settled);
    drawText();
    if (brush) drawField(brush, width, height, shift - lift);
  }

  function drawIcon(shift: number, settled: number) {
    const entry = part(now, 0, 700);
    let size = SMALL * spring(entry);
    let tilt = mix(-80, 0, out(entry));
    // It swallows the calculations one by one and holds its breath.
    calculations.forEach((_, i) => {
      const since = now - (DRAW_IN.at + i * DRAW_IN.step + DRAW_IN.length);
      if (since > 0) size += 0.035 * Math.exp(-since / 70);
    });
    size -= 0.07 * inOut(part(now, BURST - 150, 150));
    if (now >= BURST) {
      size = mix(SMALL - 0.07, 1, settled);
      tilt = 26 * Math.sin(part(now, BURST, GROW) * Math.PI) * (1 - part(now, BURST, GROW));
    }
    image.style.opacity = String(out(part(now, 0, 260)));
    image.style.transform = `translateY(${shift}px) perspective(700px) rotateY(${tilt}deg) rotateX(${-tilt / 3}deg) scale(${size})`;
    image.style.setProperty("--sheen", `${mix(-160, 160, inOut(part(now, BURST + 120, 620)))}%`);
  }

  function drawText() {
    words.forEach((word, i) => {
      const p = part(now, WORDS.at + i * WORDS.step, WORDS.length);
      word.style.opacity = String(out(p));
      word.style.transform = `translateY(${mix(22, 0, spring(p))}px)`;
    });
    math.textContent = [..."math."].map((letter, i) => {
      const isKnown = now >= MATH.at + MATH.spin + i * MATH.step;
      return isKnown ? letter : String((Math.floor(now / 45) * 7 + i * 3) % 10);
    }).join("");
    const p = part(now, BUTTON.at, BUTTON.length);
    button.style.opacity = String(p);
    button.style.transform = `translateY(${mix(12, 0, out(p))}px)`;
    button.style.pointerEvents = "none";
  }

  function drawField(brush: CanvasRenderingContext2D, width: number, height: number, up: number) {
    const density = Math.min(devicePixelRatio || 1, 2);
    if (canvas.width !== Math.round(width * density) || canvas.height !== Math.round(height * density)) {
      canvas.width = Math.round(width * density);
      canvas.height = Math.round(height * density);
    }
    brush.setTransform(density, 0, 0, density, 0, 0);
    brush.clearRect(0, 0, width, height);
    brush.textBaseline = "middle";
    const unit = Math.min(1, height / 600);
    const place = (x: number, y: number, size: number, turn: number, alpha: number) => {
      brush.setTransform(density, 0, 0, density, (width / 2 + x) * density, (height / 2 + y + up) * density);
      brush.rotate(turn);
      brush.scale(size, size);
      brush.globalAlpha = Math.min(Math.max(alpha, 0), 1);
    };
    if (now < BURST) calculations.forEach((one, i) => drawCalculation(one, i));
    else drawBurst();

    function drawCalculation(one: (typeof calculations)[number], i: number) {
      const born = FLY.at + i * FLY.step;
      const fly = part(now, born, FLY.length);
      const gone = part(now, DRAW_IN.at + i * DRAW_IN.step, DRAW_IN.length);
      if (fly === 0 || gone === 1) return;
      const [x, y] = [one.x * Math.min(370, width / 2 - 88), one.y * Math.min(248, height / 2 - 30)];
      const float = Math.sin(now / 620 + i * 1.7) * 4;
      const near = 1 - out(fly);
      brush.font = `600 17px ${family}`;
      const widths = one.tokens.map(({ text }) => brush.measureText(text).width);
      const whole = widths.reduce((sum, one) => sum + one, 0);
      const solved = part(now, born + SOLVE.after, SOLVE.length);
      // Copies a moment behind make a trail on the way in.
      for (const behind of gone > 0 ? [0.14, 0.095, 0.05, 0] : [0]) {
        const p = Math.max(gone - behind, 0) ** 2.2;
        const angle = Math.atan2(y + float, x) + 2.3 * p;
        const radius = Math.hypot(x, y + float) * (1 + near * 0.9) * (1 - p);
        const size = one.depth * unit * (1 + near * 1.3) * (1 - 0.82 * p);
        const alpha = out(fly) * mix(0.62, 1, (one.depth - 0.8) / 0.36) * (behind ? 0.16 : 1);
        let at = -whole / 2;
        one.tokens.forEach(({ role, text }, k) => {
          const isAnswer = k >= one.answer;
          const pop = isAnswer ? spring(solved) : 1;
          place(Math.cos(angle) * radius, Math.sin(angle) * radius, size, 1.1 * p, alpha * (isAnswer ? solved : 1));
          brush.fillStyle = color[role];
          brush.translate(at, mix(9, 0, pop));
          brush.fillText(text, 0, 0);
          at += widths[k]!;
        });
      }
    }

    function drawBurst() {
      brush.strokeStyle = ink;
      for (const [delay, reach, strength] of [[0, 520, 0.3], [120, 340, 0.18]] as const) {
        const p = part(now, BURST + delay, 760);
        if (p === 0 || p === 1) continue;
        place(0, 0, 1, 0, strength * (1 - p) ** 1.4);
        brush.lineWidth = mix(3, 0.5, p);
        brush.beginPath();
        brush.arc(0, 0, mix(40, reach, out(p)) * unit, 0, TAU);
        brush.stroke();
      }
      brush.lineCap = "round";
      for (const { angle, reach, length, width, delay } of streaks) {
        const p = part(now, BURST + delay, 560);
        if (p === 0 || p === 1) continue;
        const head = mix(60, reach, out(p));
        place(0, 0, unit, angle, 0.75 * (1 - p));
        brush.lineWidth = width;
        brush.beginPath();
        brush.moveTo(Math.max(head - length * Math.sin(p * Math.PI), 60), 0);
        brush.lineTo(head, 0);
        brush.stroke();
      }
      const p = part(now, BURST, 1100);
      if (p === 1) return;
      brush.textAlign = "center";
      for (const { glyph, role, angle, distance, size, turn } of particles) {
        const radius = distance * unit * out(p);
        const fall = 120 * unit * p * p;
        place(Math.cos(angle) * radius, Math.sin(angle) * radius * 0.86 + fall, unit * mix(0.3, 1.1, out(p)), turn * out(p), (1 - p) ** 1.5 * 1.3);
        brush.font = `600 ${size}px ${family}`;
        brush.fillStyle = color[role];
        brush.fillText(glyph, 0, 0);
      }
      brush.textAlign = "start";
    }
  }
}
