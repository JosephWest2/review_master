function read() {}
//       ^ def read

const limit = 3;
//    ^ def limit

function write() {}
//       ^ def write

function hidden() {}
//       ^ def hidden

export { read, limit, write as save };
