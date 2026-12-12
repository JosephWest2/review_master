import { pair } from "./session.js";

pair().catch(() => {
  document.body.textContent = "Run rvw open to pair this browser again.";
});
