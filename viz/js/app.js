import { mount as run, unmount as unmountRun } from "./views/run.js";
import { mount as results, unmount as unmountResults } from "./views/results.js";
import { mount as viz, unmount as unmountViz } from "./views/viz.js";
import { mount as experiments, unmount as unmountExperiments } from "./views/experiments.js";
import { mount as searchspace, unmount as unmountSearchspace } from "./views/searchspace.js";

const ROUTES = {
  "": run,
  run: run,
  results: results,
  viz: viz,
  searchspace: searchspace,
  experiments: experiments,
};

const root = document.getElementById("view");
const navLinks = [...document.querySelectorAll("nav a.nav-link")];

async function render() {
  unmountRun();
  unmountResults();
  unmountViz();
  unmountExperiments();
  unmountSearchspace();
  const hash = (location.hash || "#run").replace(/^#/, "");
  const mount = ROUTES[hash] || run;
  root.innerHTML = "";
  navLinks.forEach((a) => {
    const id = (a.getAttribute("href") || "").replace(/^#/, "");
    a.classList.toggle("active", id === hash || (hash === "" && id === "run"));
  });
  try {
    await mount(root);
  } catch (err) {
    root.innerHTML = "";
    const pre = document.createElement("div");
    pre.className = "msg warn";
    pre.textContent = String(err && err.stack ? err.stack : err);
    root.appendChild(pre);
  }
}

window.addEventListener("hashchange", render);
render();
