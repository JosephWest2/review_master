import { render } from "solid-js/web";
import { App } from "./App";
import "./autoscroll";
import "./themes.css";
import "./style.css";
import "./settings.css";
import "./window.css";

const root = document.getElementById("root");
if (root) render(App, root);
