import test from "node:test";
import assert from "node:assert/strict";
import { chatTextWithMath, texToText } from "../src/chatMath.ts";

test("inline TeX becomes readable text, as models write it in chat answers", () => {
  assert.equal(chatTextWithMath("The ratio is $\\pi$, about 3.14."), "The ratio is π, about 3.14.");
  assert.equal(chatTextWithMath("Area is $A = \\pi r^2$."), "Area is A = π r².");
  assert.equal(chatTextWithMath("Use \\(C = 2\\pi r\\) here."), "Use C = 2π r here.");
  assert.equal(chatTextWithMath("$\\frac{C}{d}$ is constant"), "C/d is constant");
  assert.equal(chatTextWithMath("$\\frac{x^5}{120} - \\frac{x^3}{6} + x = 0$"), "x⁵/120 - x³/6 + x = 0");
  assert.equal(chatTextWithMath("$\\sqrt{2} \\approx 1.414$"), "√2 ≈ 1.414");
  assert.equal(chatTextWithMath("$\\frac{1}{\\sqrt{2\\pi}}$"), "1/√(2π)");
  assert.equal(chatTextWithMath("$m_e$ and $x_{i+1}$ and $e^{i\\pi}$"), "mₑ and xᵢ₊₁ and e^(iπ)");
  assert.equal(chatTextWithMath("$\\sum_{n=1}^{\\infty} \\frac{1}{n^2} = \\frac{\\pi^2}{6}$"), "∑ₙ₌₁^∞ 1/n² = π²/6");
  assert.equal(chatTextWithMath("$\\text{circumference} \\times 2$"), "circumference × 2");
});

test("display math is set off and text without math is returned untouched", () => {
  assert.equal(chatTextWithMath("So:\n$$\\pi = \\frac{C}{d}$$\nDone."), "So:\n π = C/d \nDone.");
  assert.equal(chatTextWithMath("\\[ x^2 \\]"), " x² ");
  const plain = "It costs $5 or $6, and a path C:\\temp is not math. 2 * 3 ^ 4";
  assert.equal(chatTextWithMath(plain), plain);
  assert.equal(chatTextWithMath("Escaped \\$100 and \\$200 stay."), "Escaped \\$100 and \\$200 stay.");
  assert.equal(chatTextWithMath("empty $$ and $ $ stay"), "empty $$ and $ $ stay");
});

test("odd or hostile TeX never throws and never produces markup", () => {
  for (const tex of ["\\frac{1", "{{{{", "\\sqrt", "^", "x^", "\\\\", "\\unknown{a}", "a".repeat(5000),
    "{".repeat(100) + "}".repeat(100), "\\frac".repeat(50)]) {
    assert.equal(typeof texToText(tex), "string");
    assert.equal(typeof chatTextWithMath(`$${tex}$`), "string");
  }
  assert.equal(texToText("<img src=x onerror=alert(1)>"), "<img src=x onerror=alert(1)>");
  assert.equal(texToText("\\sin x + \\log y"), "sin x + log y");
});
