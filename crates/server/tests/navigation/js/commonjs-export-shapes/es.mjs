// entry: js.imp.commonjs-export-shapes
//
// An ES import of a CommonJS module takes its exports by name.
import { render } from "./api.js";
import * as api from "./api.js";

use(render);
//  ^ jump render
api.format();
//  ^ jump format
