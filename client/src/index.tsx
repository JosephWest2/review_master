import "./lines.css";
import { render } from "solid-js/web";
import { App } from "./App";
import "./autoscroll";
import { lastFileIcons } from "./fileIcons";
import { lastLook, lastStylesheet, lastText } from "./look";
import { startMotion } from "./motion";
import "./themes.css";
import "./style.css";
import "./settings.css";
import "./preview.css";
import "./parts.css";
import "./window.css";

lastStylesheet();
lastLook();
lastText();
lastFileIcons();
startMotion();
const root = document.getElementById("root");
// The page asked for the font before this script, so it is here or about to be.
// Text drawn before it would change its width.
const { fontFamily } = getComputedStyle(document.documentElement);
document.fonts
  .load(`13px ${fontFamily}`)
  .catch(() => {})
  .then(() => root && render(App, root));
