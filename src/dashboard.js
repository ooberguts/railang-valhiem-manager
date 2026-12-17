"use strict";

const icons = {
  external: "M14 4h6v6m0-6L9 15M9 5H4v15h15v-5",
  layers: "m3 7 9-5 9 5-9 5z M3 12l9 5 9-5 M3 17l9 5 9-5",
  package: "m3 7 9-5 9 5v10l-9 5-9-5z M3 7l9 5 9-5 M12 12v10 M7.5 4.5l9 5",
  download: "M12 3v12m-5-5 5 5 5-5 M4 15v5h16v-5",
  play: "M6 4v16l14-8z",
  refresh: "M20 11a8 8 0 0 0-14-5L3 9m0-5v5h5 M4 13a8 8 0 0 0 14 5l3-3m0 5v-5h-5",
  search: "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0zm-2 5 6 6",
  folder: "M2 7V5q0-1 1-1h6l3 3h9q1 0 1 1v10q0 2-2 2H4q-2 0-2-2z M2 10h20",
  check: "m5 12 4 4L19 6",
  close: "M6 6l12 12M6 18 18 6",
  server: "M3 4h18v6H3zM3 14h18v6H3zM6 7h1m-1 10h1",
  user: "M16 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4 21v-2a8 5 0 0 1 16 0v2",
  cloud: "M8 18H6a4 4 0 1 1 0-8 6 6 0 0 1 12 0 4 4 0 1 1 0 8h-2 M12 12v9m-3-3 3 3 3-3",
  archive: "M3 4h18v4H3zM5 8v12h14V8m-9 4h4",
  shield: "M12 2 3 6v5q0 7 9 11 9-4 9-11V6z M8 12l3 3 5-6",
  bow: "M3 4q15 0 17 17L3 4zm1 16L20 4m-6 0h6v6",
  portal: "M3 20h18M5 20v-9a7 8 0 0 1 14 0v9M9 17v-6a3 4 0 0 1 6 0v6",
  boat: "M2 15h20l-4 5H6zM12 3v12M9 5l-5 7h5zM15 6l4 6h-4z",
  sword: "m8 14 1-4 9-8h4v4l-8 9-4 1M5 12l7 7m-4-3-5 5m-1-2 3 3",
  code: "m7 7-5 5 5 5m10-10 5 5-5 5M14 4l-4 16",
  branch: "M10 3h4v4h-4zM3 17h5v4H3zM16 17h5v4h-5zM12 7v5H5v5m7-5h7v5",
  gem: "M2 9l5-6h10l5 6-10 12zM2 9h20M9 3 7 9l5 12 5-12-2-6",
  wand: "m3 18 12-12 3 3L6 21zM11 10l3 3M5 3v4M3 5h4m12 10v5m-2-2h5M19 2v2"
};
const modIcons = {
  BepInExPack_Valheim: "layers", Jotunn: "shield", BetterArchery: "bow",
  XPortal: "portal", ValheimRAFT: "boat", WackyEpicMMOSystem: "user",
  JsonDotNET: "code", CaptainSkillTree: "branch", EpicLoot: "gem",
  QuickStackStore: "archive", Warfare: "sword", Wizardry: "wand"
};
const $ = selector => document.querySelector(selector);
const actionButton = action => $('[data-action="' + action + '"]');
const game = $("#game");
const base = $("#base");
let rows = [];
let selected = null;
let pending = "";
let folderError = "";
let lastProgress = "";
let pathsChecked = false;

function icon(name) {
  const node = document.createElement("i");
  node.setAttribute("aria-hidden", "true");
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const path = document.createElementNS(svg.namespaceURI, "path");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-width", "1.8");
  svg.setAttribute("fill", name === "play" ? "currentColor" : "none");
  path.setAttribute("d", icons[name] || icons.package);
  svg.append(path);
  node.append(svg);
  return node;
}

function status(text, warning = false) {
  $("#status").textContent = text;
  $("#status").classList.toggle("warning", warning);
}

function classify(row) {
  if (row.installed === "Unchecked") return "unchecked";
  if (row.installed === "Not installed") return "missing";
  // BepInEx reports its runtime version independently of the Thunderstore pack.
  if (row.installed.endsWith("(runtime)") || !/^\d/.test(row.installed) || row.target === "Unknown") return "unknown";
  return row.installed.split(" ")[0] === row.target ? "current" : "outdated";
}

function summarize() {
  const count = state => rows.filter(row => row.state === state).length;
  const current = count("current");
  const needed = count("missing") + count("outdated");
  const fraction = value => rows.length ? value * 100 / rows.length : 0;
  $("#total").textContent = rows.length;
  $("#current").textContent = current;
  $("#outdated").textContent = count("outdated");
  $("#missing").textContent = count("missing");
  $("#other").textContent = rows.length - current - needed;
  $("#otherLabel").textContent = folderError ? "Unchecked" : "Unverified";
  $("#percent").textContent = folderError || !rows.length ? "–" : Math.round(fraction(current)) + "%";
  $("#ring").style.setProperty("--good", fraction(current) + "%");
  $("#ring").style.setProperty("--needs", fraction(current + needed) + "%");
  $("#ring").title = current + " of " + rows.length + " packages match their target versions";
}

function select(row) {
  selected = row;
  for (const button of document.querySelectorAll(".row")) {
    button.setAttribute("aria-pressed", String(button.dataset.key === row?.key));
  }
  $(".selection").hidden = !row;
  if (row) {
    $("#chosen").textContent = row.name;
    $("#details").textContent = row.installed + " · " + row.source;
  }
}

function cell(text, className, symbol) {
  const span = document.createElement("span");
  span.className = className;
  if (symbol) span.append(icon(symbol));
  span.append(document.createTextNode(text));
  return span;
}

function render() {
  const query = $("#search").value.toLowerCase().trim();
  const visible = rows.filter(row => (row.name + " " + row.key).toLowerCase().includes(query));
  if (!visible.includes(selected)) select(null);
  const list = $("#rows");
  list.replaceChildren();
  $("#empty").hidden = visible.length > 0;
  $("#empty").textContent = query ? "No matching mods" : "No packages to show";
  for (const row of visible) {
    const button = document.createElement("button");
    button.className = "row columns";
    button.dataset.key = row.key;
    button.setAttribute("aria-pressed", String(row === selected));
    button.title = row.installed + " · " + row.source;
    const version = row.installed.split(" (")[0];
    const cached = row.source.startsWith("ZIP cached");
    const downloadable = row.source.startsWith("download available");
    const source = cached ? "Cached" : downloadable ? "Download" : "Local ZIP";
    button.append(
      cell(row.name, "name", modIcons[row.key] || "package"),
      cell(row.state === "unknown" ? "Unverified" : version, "installed " + row.state,
        row.state === "current" ? "check" : row.state === "outdated" ? "refresh" : null),
      cell(row.target, "target"),
      cell(source, "source", downloadable ? "cloud" : "archive")
    );
    button.addEventListener("click", () => select(selected === row ? null : row));
    list.append(button);
  }
}

function setBusy(busy) {
  document.body.classList.toggle("busy", busy);
  for (const control of document.querySelectorAll("[data-action], .path input")) control.disabled = busy;
}

function request(action, key = "") {
  if (pending) return;
  pending = action;
  lastProgress = "";
  setBusy(true);
  const payload = {action, key, game:game.value.trim(), base:base.value.trim()};
  if (action === "snapshot") status("Checking mods…");
  if (action === "update") status("Checking for app updates…");
  const bridge = window.webkit?.messageHandlers?.railang || window.ipc;
  bridge.postMessage(JSON.stringify(payload));
}

function snapshot(result) {
  pathsChecked = true;
  folderError = result.folderError || "";
  rows = result.rows.map(row => ({ ...row, state: classify(row) }));
  base.title = result.base;
  game.title = game.value;
  $("#loader").textContent = folderError ? "Unchecked" : result.loader ? "Present" : "Missing";
  $("#loader").classList.toggle("warning", !folderError && !result.loader);
  actionButton("browseArmory").hidden = !rows.some(row => row.key.toLowerCase() === "fimbularmory");
  select(null);
  summarize();
  render();
}

let completion = "";
window.receive = result => {
  if (result.progress !== undefined) {
    lastProgress = result.progress;
    status(lastProgress);
    return;
  }
  const action = pending;
  pending = "";
  setBusy(false);
  if (result.error) {
    completion = "";
    status(result.error, true);
    if (action === "snapshot") snapshot({rows:[], folderError:result.error, base:""});
    return;
  }
  if (action === "defaults") {
    game.value = result.game;
    $("#version").textContent = "v" + result.version;
    for (const name of ["servers", "characters"]) actionButton(name).hidden = !result.mac;
    request("snapshot");
  } else if (action === "snapshot") {
    snapshot(result);
    status(folderError || completion || "Profile checked", Boolean(folderError));
    completion = "";
  } else if (action.startsWith("browse")) {
    if (!result.path) return;
    if (action === "browseArmory") return request("import", result.path);
    (action === "browseGame" ? game : base).value = result.path;
    request("snapshot");
  } else if (["install", "selected", "import"].includes(action)) {
    completion = lastProgress || "Installation complete";
    request("snapshot");
  } else {
    status(lastProgress || result.message || "Ready");
  }
};

for (const placeholder of document.querySelectorAll("[data-icon]")) {
  placeholder.replaceWith(icon(placeholder.dataset.icon));
}
for (const button of document.querySelectorAll("[data-action]")) {
  button.addEventListener("click", () => request(button.dataset.action, selected?.key || ""));
}
$("#search").addEventListener("input", render);
$("#deselect").addEventListener("click", () => select(null));
for (const input of [game, base]) {
  input.addEventListener("keydown", event => {
    if (event.key === "Enter") request("snapshot");
  });
  input.addEventListener("input", () => {
    if (!pathsChecked) return;
    pathsChecked = false;
    select(null);
    rows = rows.map(row => ({ ...row, installed:"Unchecked", state:"unchecked" }));
    folderError = "Paths changed. Press Enter or check mods to refresh.";
    $("#loader").textContent = "Unchecked";
    summarize();
    render();
    status(folderError);
  });
}
request("defaults");
