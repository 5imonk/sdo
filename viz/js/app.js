import { mount as home } from "./views/home.js";
import { mount as phases } from "./views/phases.js";
import { mount as criterion } from "./views/criterion.js";
import { mount as rknn } from "./views/rknn.js";

const ROUTES = {
  "": home,
  home: home,
  phases: phases,
  criterion: criterion,
  rknn: rknn,
};

const root = document.getElementById("view");
const navLinks = [...document.querySelectorAll("nav a.nav-link")];

async function render() {
  const hash = (location.hash || "#home").replace(/^#/, "");
  const mount = ROUTES[hash] || home;
  root.innerHTML = "";
  navLinks.forEach((a) => {
    const id = (a.getAttribute("href") || "").replace(/^#/, "");
    a.classList.toggle("active", id === hash || (hash === "" && id === "home"));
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
