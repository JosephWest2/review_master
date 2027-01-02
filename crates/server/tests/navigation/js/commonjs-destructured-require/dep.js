function read() {}
//       ^ def read
const helper = () => 1;
//    ^ def helper

module.exports = {
    read,
    write: helper,
    close() {},
//  ^ def close
    size: 3,
};
