// Pins the design tokens: required values, contrast on every band in the dark scheme and its high-contrast variant, and focus styles.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

// Design tokens are plain CSS custom properties. This test reads the token file, resolves the
// custom properties the browser would use for each contrast preference, and
// checks the WCAG contrast ratios the design requires. Expected thresholds come from WCAG 2.2:
// 4.5:1 for text, 3:1 for non-text UI (input borders, graph lines, tooltip border, focus ring).

const tokensCss = readFileSync(new URL("../../src/tokens.css", import.meta.url), "utf8");
const stylesCss = readFileSync(new URL("../../src/styles.css", import.meta.url), "utf8");
const scrollFrameCss = readFileSync(new URL("../../src/scrollFrame.css", import.meta.url), "utf8");

// The app has one colour scheme (dark). The only media query left in the tokens is the contrast preference.
type Env = { contrast: "no-preference" | "more" };

// Every :root block in document order, with the media query it sits under (if any).
function rootBlocks(css: string): { query: string | null; body: string }[] {
  const re = /(?:@media\s*([^{]+)\{\s*)?:root\s*\{([^}]*)\}\s*(\})?/g;
  const blocks: { query: string | null; body: string }[] = [];
  for (const m of css.matchAll(re)) {
    blocks.push({ query: m[1]?.trim() ?? null, body: m[2] });
  }
  return blocks;
}

// True when every (feature: value) condition in the media query holds for this environment.
function queryMatches(query: string | null, env: Env): boolean {
  if (query === null) return true;
  const conditions = [...query.matchAll(/\(\s*([a-z-]+)\s*:\s*([a-z-]+)\s*\)/g)];
  if (conditions.length === 0) throw new Error("unsupported media query: " + query);
  return conditions.every(([, feature, value]) => {
    if (feature === "prefers-contrast") return value === env.contrast;
    throw new Error("unsupported media feature: " + feature);
  });
}

// The resolved token values for one environment: later matching blocks win, as in the cascade.
function resolveTokens(css: string, env: Env): Record<string, string> {
  const vars: Record<string, string> = {};
  for (const block of rootBlocks(css)) {
    if (!queryMatches(block.query, env)) continue;
    for (const [, name, value] of block.body.matchAll(/--([a-z0-9-]+)\s*:\s*(#[0-9a-fA-F]{6})\s*;/g)) {
      vars[name] = value;
    }
  }
  return vars;
}

function luminance(hex: string): number {
  const channels = [1, 3, 5].map((i) => {
    const v = parseInt(hex.slice(i, i + 2), 16) / 255;
    return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
}

export function contrastRatio(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

// [foreground token, background token, minimum ratio, what it is]
const PAIRS: [string, string, number, string][] = [
  ["content", "surface", 4.5, "body text"],
  ["content", "surface-raised", 4.5, "text on raised surface and tooltip"],
  ["content", "surface-hover", 4.5, "text on hovered control"],
  ["content", "surface-active", 4.5, "text on pressed control"],
  ["content", "surface-selected", 4.5, "text on selected row or toggle"],
  ["content-muted", "surface", 4.5, "muted text"],
  ["content-muted", "surface-raised", 4.5, "muted text on raised surface"],
  ["content-muted", "surface-active", 4.5, "muted text on pressed control"],
  ["content-muted", "surface-hover", 4.5, "muted text on hovered row or control"],
  ["content-muted", "surface-selected", 4.5, "muted text on selected control"],
  ["accent-ink", "surface", 4.5, "accent used as text"],
  ["accent-ink", "surface-raised", 4.5, "accent used as text on raised surface"],
  ["link", "surface", 4.5, "link text"],
  ["link", "surface-raised", 4.5, "link text on raised surface"],
  ["danger", "surface", 4.5, "error text"],
  ["danger", "surface-raised", 4.5, "error text on raised surface"],
  ["border-control", "surface", 3, "input borders on surface"],
  ["border-control", "surface-raised", 3, "input borders and tooltip border on raised"],
  ["focus", "surface", 3, "focus ring on surface"],
  ["focus", "surface-raised", 3, "focus ring on raised surface"],
  ["graph-edge", "surface", 3, "graph lines"],
  ["node", "surface", 3, "graph node fill"],
  ["accent", "surface", 3, "focus node fill"],
  // Scroll frame (scrollFrame.css): ink on the paper at 7:1, muted text 4.5:1, the pale edge 3:1 on the app surfaces.
  ["scroll-ink", "scroll-paper", 7, "ink on the scroll paper"],
  ["scroll-ink", "scroll-paper-deep", 7, "ink on the darker scroll paper"],
  ["scroll-muted", "scroll-paper", 4.5, "muted ink on the scroll paper"],
  ["scroll-edge", "surface", 3, "scroll frame edge on the surface"],
  ["scroll-edge", "surface-raised", 3, "scroll frame edge on the raised surface"],
];

const REQUIRED = [
  "surface", "surface-raised", "surface-hover", "surface-active", "surface-selected",
  "border", "border-control", "content", "content-muted", "accent", "accent-ink", "link",
  "node", "danger", "focus", "graph-edge",
  "scroll-paper", "scroll-paper-deep", "scroll-edge", "scroll-edge-soft", "scroll-ink", "scroll-muted",
];

const ENVIRONMENTS: Env[] = [
  { contrast: "no-preference" },
  { contrast: "more" },
];

// Dark only (DM decision, ticket 09): one palette, no light scheme and no colour-scheme switching anywhere in the app.
test("the app has no light scheme: no prefers-color-scheme rule and no light colour-scheme", () => {
  for (const [name, css] of [["tokens.css", tokensCss], ["styles.css", stylesCss], ["scrollFrame.css", scrollFrameCss]]) {
    assert.doesNotMatch(css, /prefers-color-scheme/, `${name} must not switch on prefers-color-scheme`);
    assert.doesNotMatch(css, /color-scheme:\s*light/, `${name} must not declare a light colour-scheme`);
  }
  assert.match(stylesCss, /color-scheme:\s*dark/);
});

for (const env of ENVIRONMENTS) {
  const label = `dark scheme, contrast ${env.contrast}`;

  test(`every required token is defined for ${label}`, () => {
    const vars = resolveTokens(tokensCss, env);
    for (const name of REQUIRED) {
      assert.ok(vars[name], `missing --${name}`);
    }
  });

  for (const [fg, bg, min, what] of PAIRS) {
    test(`${what}: --${fg} on --${bg} >= ${min}:1 (${label})`, () => {
      const vars = resolveTokens(tokensCss, env);
      const ratio = contrastRatio(vars[fg], vars[bg]);
      assert.ok(ratio >= min, `${fg} ${vars[fg]} on ${bg} ${vars[bg]} is ${ratio.toFixed(2)}:1`);
    });
  }
}

test("the stylesheet has a global focus-visible ring and reduced-motion handling", () => {
  assert.match(stylesCss, /:focus-visible\s*\{[^}]*outline:\s*2px/);
  assert.match(stylesCss, /outline-offset:\s*2px/);
  assert.match(stylesCss, /@media \(prefers-reduced-motion: reduce\)/);
});

test("the stylesheets have no literal font size below 12px", () => {
  const sizes = [...`${stylesCss}\n${scrollFrameCss}`.matchAll(/font-size:\s*(\d+(?:\.\d+)?)px/g)].map((m) => Number(m[1]));
  assert.ok(sizes.length > 0);
  for (const s of sizes) assert.ok(s >= 12, `font-size ${s}px is below 12px`);
});

// Type scale (ticket 01): body text is 14px and the smallest text token is 12px. Sizes are px tokens.
function typeTokens(css: string): Record<string, number> {
  const sizes: Record<string, number> = {};
  for (const [, name, value] of css.matchAll(/--(text-[a-z0-9-]+)\s*:\s*(\d+(?:\.\d+)?)px\s*;/g)) {
    sizes[name] = Number(value);
  }
  return sizes;
}

// Ticket 09: Alegreya has a smaller x-height than the system UI font, so the body is 15px (was 14px).
test("body text token is 15px and every type token is at least 12px", () => {
  const sizes = typeTokens(tokensCss);
  assert.equal(sizes["text-base"], 15, "--text-base must be 15px");
  assert.ok(Object.keys(sizes).length >= 4, "the type scale must define its size tokens");
  for (const [name, px] of Object.entries(sizes)) {
    assert.ok(px >= 12, `--${name} is ${px}px, below 12px`);
  }
});

test("the body uses the base text token", () => {
  assert.match(stylesCss, /body\s*\{[^}]*font-size:\s*var\(--text-base\)/);
});

// Tier band colours (ticket 20): eight hues, band-0 to band-6 for Tier colour slots 0 to 6 and
// band-7 for the No Tier band. Each band must carry its Tier name and Node labels (4.5:1), Nodes and
// links (3:1), and the bands must be told apart by hue, not only by lightness.
const BANDS = Array.from({ length: 8 }, (_, i) => `band-${i}`);
const TIER_BANDS = BANDS.slice(0, 7);

// Hue of a colour in degrees, from its RGB channels (HSL hue).
export function hueOf(hex: string): number {
  const r = parseInt(hex.slice(1, 3), 16) / 255;
  const g = parseInt(hex.slice(3, 5), 16) / 255;
  const b = parseInt(hex.slice(5, 7), 16) / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const d = max - min;
  if (d === 0) return 0;
  let h: number;
  if (max === r) h = ((g - b) / d) % 6;
  else if (max === g) h = (b - r) / d + 2;
  else h = (r - g) / d + 4;
  return (h * 60 + 360) % 360;
}

function hueGap(a: number, b: number): number {
  const d = Math.abs(a - b) % 360;
  return Math.min(d, 360 - d);
}

for (const env of ENVIRONMENTS) {
  const label = `${env.contrast === "more" ? "high contrast" : "default"}, dark`;

  test(`every band token is defined for ${label}`, () => {
    const vars = resolveTokens(tokensCss, env);
    for (const name of BANDS) assert.ok(vars[name], `missing --${name}`);
  });

  test(`band tag text and Node labels meet 4.5:1 on every band (${label})`, () => {
    const vars = resolveTokens(tokensCss, env);
    for (const band of BANDS) {
      const ratio = contrastRatio(vars.content, vars[band]);
      assert.ok(ratio >= 4.5, `content on ${band} is ${ratio.toFixed(2)}:1`);
    }
  });

  test(`Node fill and links meet 3:1 on every band (${label})`, () => {
    const vars = resolveTokens(tokensCss, env);
    for (const band of BANDS) {
      assert.ok(contrastRatio(vars.node, vars[band]) >= 3, `node on ${band}`);
      assert.ok(contrastRatio(vars["graph-edge"], vars[band]) >= 3, `graph-edge on ${band}`);
    }
  });

  test(`the seven Tier bands have hues at least 25 degrees apart (${label})`, () => {
    const vars = resolveTokens(tokensCss, env);
    for (let i = 0; i < TIER_BANDS.length; i++) {
      for (let j = i + 1; j < TIER_BANDS.length; j++) {
        const gap = hueGap(hueOf(vars[TIER_BANDS[i]]), hueOf(vars[TIER_BANDS[j]]));
        assert.ok(gap >= 25, `${TIER_BANDS[i]} and ${TIER_BANDS[j]} are ${gap.toFixed(1)} degrees apart`);
      }
    }
  });

  test(`the No Tier band differs from every Tier band by lightness (${label})`, () => {
    const vars = resolveTokens(tokensCss, env);
    for (const band of TIER_BANDS) {
      const ratio = contrastRatio(vars["band-7"], vars[band]);
      assert.ok(ratio >= 1.1, `band-7 and ${band} differ only ${ratio.toFixed(2)}:1`);
    }
  });
}

test("each Tier colour swatch takes its band colour from data-slot", () => {
  for (let slot = 0; slot < 7; slot++) {
    assert.match(stylesCss, new RegExp(`\\.tier-swatch\\[data-slot="${slot}"\\][^{]*\\{[^}]*var\\(--band-${slot}\\)`));
  }
});
// Ghosted Edges (ticket 28): past Edges draw their line and label in content-muted, rumored Edges
// keep graph-edge with a dotted line. Lines need 3:1 and labels 4.5:1 against the surface and every band.
for (const env of ENVIRONMENTS) {
  const label = `${env.contrast === "more" ? "high contrast" : "default"}, dark`;

  test(`past Edge lines (content-muted) meet 3:1 on every band and the surface (${label})`, () => {
    const vars = resolveTokens(tokensCss, env);
    for (const bg of [...BANDS, "surface", "surface-raised"]) {
      const ratio = contrastRatio(vars["content-muted"], vars[bg]);
      assert.ok(ratio >= 3, `past line on ${bg} is ${ratio.toFixed(2)}:1`);
    }
  });

  test(`past Edge labels (content-muted) meet 4.5:1 on every band and the surface (${label})`, () => {
    const vars = resolveTokens(tokensCss, env);
    for (const bg of [...BANDS, "surface", "surface-raised"]) {
      const ratio = contrastRatio(vars["content-muted"], vars[bg]);
      assert.ok(ratio >= 4.5, `past label on ${bg} is ${ratio.toFixed(2)}:1`);
    }
  });

  test(`rumor Edge lines (graph-edge) and labels (content) meet their ratios on every band (${label})`, () => {
    const vars = resolveTokens(tokensCss, env);
    for (const bg of BANDS) {
      assert.ok(contrastRatio(vars["graph-edge"], vars[bg]) >= 3, `rumor line on ${bg}`);
      assert.ok(contrastRatio(vars.content, vars[bg]) >= 4.5, `rumor label on ${bg}`);
    }
  });
}
