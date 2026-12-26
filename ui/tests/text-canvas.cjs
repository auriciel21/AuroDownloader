// Contexte 2D minimal pour axe-core dans jsdom (qui n'a pas de canvas : `getContext` y rend
// null). Depuis axe-core 4.14, la règle `label-content-name-mismatch` (WCAG 2.5.3) mesure
// chaque texte au canvas pour écarter les icônes en ligature (polices d'icônes). Nos pages
// n'en ont aucune (pas de `@font-face`, polices du système seulement) : ce contexte dessine
// chaque caractère à la même largeur et en pixels pleins, ce qui fait lire tout texte comme
// du texte, jamais comme une icône. La règle s'exécute donc en entier, sur le vrai texte.
// Partagé par ui/tests/axe.test.js, ui/tests/live.test.js et extension/tests/a11y.test.cjs.
"use strict";

function plainTextCanvas(window) {
  const proto = window.HTMLCanvasElement.prototype;
  proto.getContext = function getContext(kind) {
    if (kind !== "2d") return null;
    const canvas = this;
    return {
      canvas,
      font: "",
      textAlign: "start",
      textBaseline: "alphabetic",
      measureText: (text) => ({ width: 10 * Array.from(String(text)).length }),
      fillText() {},
      clearRect() {},
      getImageData: (x, y, width, height) => ({
        data: new Uint8ClampedArray(Math.max(1, Math.ceil(width) * Math.ceil(height)) * 4).fill(255),
      }),
    };
  };
}

module.exports = { plainTextCanvas };
