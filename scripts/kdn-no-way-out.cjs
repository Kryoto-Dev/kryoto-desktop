// Loaded into kryo.to by scripts/kdn-full-tests.mjs (node --require): a
// connection to anything but this machine is refused, and written to the file
// KDN_NO_WAY_OUT names. The tests end by reading it.
const net = require('node:net')
const fs = require('node:fs')

const here = (host) => !host || ['localhost', '127.0.0.1', '::1', '[::1]'].includes(host) || /^127\./.test(host)
const connect = net.Socket.prototype.connect
net.Socket.prototype.connect = function (...args) {
  const first = Array.isArray(args[0]) ? args[0][0] : args[0]
  const host = first && typeof first === 'object' ? (first.path ? null : (first.host ?? first.servername)) : typeof args[1] === 'string' ? args[1] : null
  if (here(host)) return connect.apply(this, args)
  if (process.env.KDN_NO_WAY_OUT) fs.appendFileSync(process.env.KDN_NO_WAY_OUT, `${host}\n`)
  process.nextTick(() => this.destroy(Object.assign(new Error(`${host} is not on this machine`), { code: 'ECONNREFUSED' })))
  return this
}
