// Parity stub for `tonone-hook noop`: drain stdin, print nothing, exit 0.
process.stdin.resume();
process.stdin.on("end", () => process.exit(0));
