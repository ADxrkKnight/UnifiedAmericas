// Vertex Launcher — HiDPI Animated Signature Backdrop
// Renders a refined, high-DPI animated interpretation of Vertex's abstract silk
// aurora wave and subtle 3D perspective floor mesh in the Vertex V logo palette
// (Electric Indigo #5214EE -> Royal Violet #9C1CF4 -> Neon Magenta #EE1BB8).
// Automatically pauses whenever `body.game-on` is active or window is hidden.
"use strict";

(function () {
  const canvas = document.getElementById("bg-canvas");
  if (!canvas) return;
  const ctx = canvas.getContext("2d", { alpha: false });
  if (!ctx) return;

  const reducedMotion = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  let width = 0;
  let height = 0;
  let dpr = 1;
  let rafId = null;
  let lastTs = 0;
  let elapsed = 8.4;

  let targetMx = 0;
  let targetMy = 0;
  let mx = 0;
  let my = 0;

  // Fine, restrained dust motes (tiny and subtle, never big blobs)
  const MOTES = Array.from({ length: 24 }, (_, i) => {
    const s1 = Math.sin(i * 127.1 + 311.7) * 43758.5453;
    const s2 = Math.sin(i * 269.5 + 183.3) * 43758.5453;
    const s3 = Math.sin(i * 419.2 + 97.1) * 43758.5453;
    const r1 = s1 - Math.floor(s1);
    const r2 = s2 - Math.floor(s2);
    const r3 = s3 - Math.floor(s3);
    return {
      u: 0.25 + r1 * 0.75,
      bandOffset: (r2 - 0.5) * 0.36,
      speed: 0.008 + r3 * 0.012,
      radius: 0.65 + r2 * 0.95,
      phase: r1 * Math.PI * 2,
      hueMix: r3,
    };
  });

  function resize() {
    dpr = Math.min(window.devicePixelRatio || 1, 2.5);
    width = Math.max(1, window.innerWidth);
    height = Math.max(1, window.innerHeight);
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    canvas.style.width = width + "px";
    canvas.style.height = height + "px";
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    if (reducedMotion || isPaused()) drawFrame(elapsed);
  }

  function isPaused() {
    return document.hidden || document.body.classList.contains("game-on");
  }

  // Smooth organic S-curve sweeping across the viewport like flowing silk
  function silkSpineY(u, t, phase, ampScale) {
    // Graceful S-curve: starts low on left, rises smoothly through mid-right, sweeps up top-right
    const base = height * (0.94 - Math.pow(u, 1.15) * 0.86);
    const sBend = Math.sin(u * Math.PI * 2.0 - 0.8) * height * 0.085;
    const flow1 = Math.sin(u * 3.1 - t * 0.42 + phase) * height * 0.048 * ampScale;
    const flow2 = Math.cos(u * 5.2 + t * 0.26 - phase * 0.8) * height * 0.018 * ampScale;
    const parallax = my * height * 0.016 * (0.2 + u * 0.8);
    return base + sBend + flow1 + flow2 + parallax;
  }

  function drawBase(t) {
    // Deep velvet obsidian backdrop
    const bg = ctx.createLinearGradient(0, 0, width, height);
    bg.addColorStop(0.0, "#05030a");
    bg.addColorStop(0.55, "#070412");
    bg.addColorStop(1.0, "#0d041a");
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, width, height);

    const pulse = 0.5 + 0.5 * Math.sin(t * 0.35);
    const px = mx * width * 0.02;
    const py = my * height * 0.02;

    // Soft atmospheric magenta aurora wash in upper-right
    const g1 = ctx.createRadialGradient(
      width * 0.88 + px,
      height * 0.18 + py,
      0,
      width * 0.86 + px,
      height * 0.22 + py,
      Math.max(width, height) * 0.62,
    );
    g1.addColorStop(0.0, `rgba(232, 24, 178, ${0.19 + pulse * 0.04})`);
    g1.addColorStop(0.36, "rgba(154, 22, 224, 0.09)");
    g1.addColorStop(1.0, "rgba(6, 3, 14, 0)");
    ctx.fillStyle = g1;
    ctx.fillRect(0, 0, width, height);

    // Deep indigo undertone in lower-mid-right
    const g2 = ctx.createRadialGradient(
      width * 0.58 - px * 0.5,
      height * 0.78 - py * 0.5,
      0,
      width * 0.58 - px * 0.5,
      height * 0.78 - py * 0.5,
      Math.max(width, height) * 0.52,
    );
    g2.addColorStop(0.0, `rgba(82, 20, 245, ${0.15 + (1 - pulse) * 0.03})`);
    g2.addColorStop(0.5, "rgba(56, 14, 168, 0.05)");
    g2.addColorStop(1.0, "rgba(5, 3, 10, 0)");
    ctx.fillStyle = g2;
    ctx.fillRect(0, 0, width, height);
  }

  function drawPerspectiveFloor(t) {
    // Delicate perspective wire mesh floor tucked smoothly in the lower-right
    const vpX = width * (0.90 + mx * 0.025);
    const vpY = height * (0.50 + my * 0.015);
    const fov = width * 0.70;
    const camY = 1.78;

    const cols = 18;
    const rows = 16;
    const zMin = 1.25;
    const zMax = 14.0;
    const zSpan = zMax - zMin;
    const scroll = (t * 0.28) % 1;

    function project(gx, gz) {
      const wave =
        Math.sin(gx * 0.45 + gz * 0.40 - t * 0.45) * 0.18 +
        Math.cos(gx * 0.75 - gz * 0.30 + t * 0.28) * 0.08;
      const y = camY + wave;
      const scale = fov / gz;
      return {
        x: vpX + (gx - 2.6) * scale * 0.50,
        y: vpY + y * scale * 0.35,
      };
    }

    ctx.save();
    ctx.lineCap = "round";

    for (let r = 0; r < rows; r++) {
      const f = (r + scroll) / rows;
      const gz = zMin + f * f * zSpan;
      const depthAlpha = Math.sin(Math.min(1, f) * Math.PI) * 0.17;
      if (depthAlpha <= 0.008) continue;

      const grad = ctx.createLinearGradient(width * 0.25, 0, width, 0);
      grad.addColorStop(0.0, "rgba(92, 34, 255, 0)");
      grad.addColorStop(0.35, `rgba(116, 36, 255, ${depthAlpha * 0.65})`);
      grad.addColorStop(0.75, `rgba(196, 34, 232, ${depthAlpha})`);
      grad.addColorStop(1.0, `rgba(240, 38, 186, ${depthAlpha * 1.1})`);
      ctx.strokeStyle = grad;
      ctx.lineWidth = 0.6 + (1 - f) * 0.4;

      ctx.beginPath();
      for (let c = 0; c <= cols; c++) {
        const gx = -5 + (c / cols) * 16;
        const p = project(gx, gz);
        if (c === 0) ctx.moveTo(p.x, p.y);
        else ctx.lineTo(p.x, p.y);
      }
      ctx.stroke();
    }

    for (let c = 0; c <= cols; c++) {
      const gx = -5 + (c / cols) * 16;
      const mix = c / cols;
      const alpha = mix * 0.13;
      if (alpha <= 0.01) continue;
      const rCol = Math.round(92 + mix * 148);
      const gCol = Math.round(28 + mix * 14);
      const bCol = Math.round(255 - mix * 70);
      ctx.strokeStyle = `rgba(${rCol}, ${gCol}, ${bCol}, ${alpha})`;
      ctx.lineWidth = 0.65;

      ctx.beginPath();
      for (let s = 0; s <= 16; s++) {
        const f = s / 16;
        const gz = zMin + f * f * zSpan;
        const p = project(gx, gz);
        if (s === 0) ctx.moveTo(p.x, p.y);
        else ctx.lineTo(p.x, p.y);
      }
      ctx.stroke();
    }

    ctx.restore();
  }

  function drawSilkWaves(t) {
    ctx.save();
    ctx.globalCompositeOperation = "lighter";

    // Layered soft volumetric aurora waves (organic silk folds, not rigid straight bands)
    const layers = [
      { phase: 0.0, amp: 1.05, spread: 0.22, alpha: 0.15, yShift: 0.04, crest: 0.0 },
      { phase: 0.9, amp: 0.95, spread: 0.13, alpha: 0.21, yShift: 0.0, crest: 0.58 },
      { phase: 2.1, amp: 1.12, spread: 0.085, alpha: 0.18, yShift: -0.045, crest: 0.42 },
      { phase: 3.4, amp: 0.82, spread: 0.055, alpha: 0.14, yShift: 0.075, crest: 0.30 },
    ];

    const steps = 72;
    for (const ly of layers) {
      const topPts = new Array(steps + 1);
      const botPts = new Array(steps + 1);

      for (let i = 0; i <= steps; i++) {
        const u = i / steps;
        const x = -width * 0.05 + u * width * 1.12;
        const cy = silkSpineY(u, t, ly.phase, ly.amp) + height * ly.yShift;
        const swell = 0.32 + 0.68 * Math.pow(Math.sin(u * Math.PI * 0.95 + ly.phase * 0.25), 2);
        const half = height * ly.spread * swell * (0.55 + u * 0.65);
        topPts[i] = [x, cy - half * 0.52];
        botPts[i] = [x, cy + half * 0.48];
      }

      // Soft vertical-to-diagonal volumetric fill
      const fill = ctx.createLinearGradient(width * 0.15, height, width, 0);
      fill.addColorStop(0.0, "rgba(72, 18, 232, 0)");
      fill.addColorStop(0.28, `rgba(92, 24, 255, ${ly.alpha * 0.72})`);
      fill.addColorStop(0.58, `rgba(176, 22, 244, ${ly.alpha})`);
      fill.addColorStop(0.84, `rgba(238, 26, 178, ${ly.alpha * 1.15})`);
      fill.addColorStop(1.0, `rgba(255, 84, 206, ${ly.alpha * 0.85})`);

      ctx.beginPath();
      ctx.moveTo(topPts[0][0], topPts[0][1]);
      for (let i = 1; i <= steps; i++) ctx.lineTo(topPts[i][0], topPts[i][1]);
      for (let i = steps; i >= 0; i--) ctx.lineTo(botPts[i][0], botPts[i][1]);
      ctx.closePath();
      ctx.fillStyle = fill;
      ctx.fill();

      // Luminous silk crest highlight with soft optical bloom
      if (ly.crest > 0) {
        const crestGrad = ctx.createLinearGradient(width * 0.12, height, width, 0);
        crestGrad.addColorStop(0.0, "rgba(110, 48, 255, 0)");
        crestGrad.addColorStop(0.30, `rgba(150, 86, 255, ${ly.crest * 0.45})`);
        crestGrad.addColorStop(0.64, `rgba(232, 108, 255, ${ly.crest * 0.78})`);
        crestGrad.addColorStop(0.88, `rgba(255, 188, 242, ${ly.crest})`);
        crestGrad.addColorStop(1.0, `rgba(255, 228, 250, ${ly.crest * 0.8})`);

        ctx.save();
        ctx.shadowColor = "rgba(238, 38, 198, 0.55)";
        ctx.shadowBlur = 14;
        ctx.strokeStyle = crestGrad;
        ctx.lineWidth = 1.4;
        ctx.beginPath();
        ctx.moveTo(topPts[0][0], topPts[0][1]);
        for (let i = 1; i <= steps; i++) ctx.lineTo(topPts[i][0], topPts[i][1]);
        ctx.stroke();
        ctx.restore();
      }
    }

    ctx.restore();
  }

  function drawMotes(t) {
    ctx.save();
    ctx.globalCompositeOperation = "lighter";
    for (const m of MOTES) {
      const u = 0.25 + ((m.u - 0.25 + t * m.speed) % 0.75);
      const x = u * width * 1.04;
      const y =
        silkSpineY(u, t, 0.9, 0.95) +
        m.bandOffset * height +
        Math.sin(t * 0.75 + m.phase) * 10;
      const edgeFade = Math.sin(((u - 0.25) / 0.75) * Math.PI);
      const twinkle = 0.4 + 0.6 * Math.sin(t * 1.4 + m.phase);
      const alpha = edgeFade * twinkle * 0.45;
      if (alpha <= 0.02) continue;

      const r = Math.round(145 + m.hueMix * 110);
      const g = Math.round(78 + m.hueMix * 75);
      const b = Math.round(255 - m.hueMix * 30);

      const halo = ctx.createRadialGradient(x, y, 0, x, y, m.radius * 3.8);
      halo.addColorStop(0, `rgba(255, 238, 255, ${alpha})`);
      halo.addColorStop(0.4, `rgba(${r}, ${g}, ${b}, ${alpha * 0.4})`);
      halo.addColorStop(1, `rgba(${r}, ${g}, ${b}, 0)`);
      ctx.fillStyle = halo;
      ctx.beginPath();
      ctx.arc(x, y, m.radius * 3.8, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  function drawFrame(t) {
    mx += (targetMx - mx) * 0.04;
    my += (targetMy - my) * 0.04;
    drawBase(t);
    drawPerspectiveFloor(t);
    drawSilkWaves(t);
    drawMotes(t);
  }

  function tick(ts) {
    rafId = null;
    if (isPaused()) {
      lastTs = 0;
      return;
    }
    if (lastTs) {
      const dt = Math.min(0.05, (ts - lastTs) / 1000);
      elapsed += dt;
    }
    lastTs = ts;
    drawFrame(elapsed);
    if (!reducedMotion) {
      rafId = requestAnimationFrame(tick);
    }
  }

  function syncLoop() {
    if (isPaused()) {
      if (rafId != null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      lastTs = 0;
      return;
    }
    if (reducedMotion) {
      drawFrame(elapsed);
      return;
    }
    if (rafId == null) {
      lastTs = 0;
      rafId = requestAnimationFrame(tick);
    }
  }

  window.addEventListener("resize", resize);
  window.addEventListener("pointermove", (e) => {
    if (width <= 0 || height <= 0) return;
    targetMx = (e.clientX / width - 0.5) * 2;
    targetMy = (e.clientY / height - 0.5) * 2;
  }, { passive: true });
  document.addEventListener("visibilitychange", syncLoop);

  const observer = new MutationObserver(syncLoop);
  observer.observe(document.body, { attributes: true, attributeFilter: ["class"] });

  resize();
  syncLoop();
})();
