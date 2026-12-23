import { render } from "solid-js/web";
import { App } from "./App";
import "./autoscroll";
import { lastLook } from "./look";
import "./themes.css";
import "./style.css";
import "./settings.css";
import "./preview.css";
import "./window.css";

lastLook();
const root = document.getElementById("root");
if (root) render(App, root);
