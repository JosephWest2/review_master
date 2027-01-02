function render() {}
//       ^ def render
const { parse } = require("./base");

module.exports = {
    parse,
    // Drawing.
    render,
    parse2: parse,
    format: function () {},
//  ^ def format
};
