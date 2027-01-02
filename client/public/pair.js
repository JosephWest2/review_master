import { pair } from "./session.js";

pair().catch(() => {
  document.body.textContent =
    "Run rvw open --browser to pair this browser again.";
});
