module.exports = require("./overwritten");
const fresh = () => {};
Object.assign(module.exports, { nineteen: fresh });
Object.defineProperty(module.exports, "twenty", { value: fresh });
