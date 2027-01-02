// entry: all.def.skipped-file-marks-side-incomplete
function test(naïve) {
//            ^ def local
    return naïve;
//         ^ jump local; marked without A.js
}
class Local {
    #num = 2;
//   ^ def private
    read() { return this.#num; }
//                        ^ jump private; marked without A.js
}
