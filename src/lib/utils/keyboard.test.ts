import assert from "node:assert/strict";
import { formatKeyCombination, getKeyName, normalizeKey } from "./keyboard";

const keyboardEvent = (value: { code?: string; key?: string }): KeyboardEvent =>
  value as KeyboardEvent;

const compoundKeys = [
  ["ScrollLock", "scrolllock", "Scroll Lock"],
  ["CapsLock", "capslock", "Caps Lock"],
  ["NumLock", "numlock", "Num Lock"],
  ["PageUp", "pageup", "Page Up"],
  ["PageDown", "pagedown", "Page Down"],
  ["PrintScreen", "printscreen", "Print Screen"],
] as const;

for (const [code, stored, displayed] of compoundKeys) {
  assert.equal(getKeyName(keyboardEvent({ code })), stored);
  assert.equal(formatKeyCombination(stored, "linux"), displayed);
}

assert.equal(getKeyName(keyboardEvent({ key: "CapsLock" })), "capslock");
assert.equal(
  getKeyName(keyboardEvent({ code: "AudioVolumeUp" })),
  "audiovolumeup",
);

// Teclas comuns: cada família de `code` tem a sua regra de nome.
assert.equal(getKeyName(keyboardEvent({ code: "F5" })), "f5");
assert.equal(getKeyName(keyboardEvent({ code: "KeyA" })), "a");
assert.equal(getKeyName(keyboardEvent({ code: "Digit7" })), "7");
assert.equal(getKeyName(keyboardEvent({ code: "Numpad3" })), "numpad 3");
assert.equal(getKeyName(keyboardEvent({ code: "BracketLeft" })), "[");

// Sem `code`, o nome vem de `key`; sem os dois, sobra o código numérico.
assert.equal(getKeyName(keyboardEvent({ key: "Escape" })), "esc");
assert.equal(getKeyName(keyboardEvent({ key: "Q" })), "q");
assert.equal(getKeyName(keyboardEvent({})), "unknown-0");

// Exibição: lado do modificador na frente, `fn` minúsculo, vazio continua vazio.
assert.equal(
  formatKeyCombination("option_left+shift_right+f1", "macos"),
  "Left Option + Right Shift + F1",
);
assert.equal(formatKeyCombination("fn+a", "macos"), "fn + A");
assert.equal(formatKeyCombination("", "linux"), "");

// Modificadores com lado viram o nome simples; o resto passa intacto.
assert.equal(normalizeKey("left shift"), "shift");
assert.equal(normalizeKey("right ctrl"), "ctrl");
assert.equal(normalizeKey("space"), "space");

console.log("keyboard: all assertions passed");
