# Reference only

The Node.js backend of rc20 and older. Since rc21 nothing here is shipped, except that backend/pin.cjs still updates shell/runtime-pins.json.
checks/compare.cjs sends the same requests to it (target/backend, made by backend/prepare.cjs) and to the Rust code and compares the answers. Do not add features here.
