import { render } from "solid-js/web";
import { App } from "./App";
import "./autoscroll";
import { lastLook, lastText } from "./look";
import { startMotion } from "./motion";
import "./themes.css";
import "./style.css";
import "./settings.css";
import "./preview.css";
import "./parts.css";
import "./window.css";

lastLook();
lastText();
startMotion();
const root = document.getElementById("root");
if (root) render(App, root);
