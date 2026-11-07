const assert = require('assert')
const { DEFAULT_SERVER_URL, normalizeServerUrl } = require('../dist/server-url')

// The default address has port 8080; the cases below use another port, so that an input the
// function gave up on (and answered with the default) can never look like the right answer.
suite('serverUrl normalisation', () => {
  test('a listening address is replaced by localhost, whatever way it is written (R1012)', () => {
    const cases = [
      ['http://0.0.0.0:9123', 'http://localhost:9123'],
      ['http://[::]:9123', 'http://localhost:9123'],
      ['[::]:9123', 'http://localhost:9123'],
      ['0.0.0.0:9123', 'http://localhost:9123'],
      ['http://[0:0:0:0:0:0:0:0]:9123', 'http://localhost:9123'],
      ['http://[::0]:9123', 'http://localhost:9123'],
      ['http://0:9123', 'http://localhost:9123'],
      ['https://0.0.0.0:9443', 'https://localhost:9443'],
      ['https://[::]:9443', 'https://localhost:9443'],
      ['http://0.0.0.0', 'http://localhost'],
      ['http://[::]/', 'http://localhost']
    ]
    for (const [input, expected] of cases) {
      assert.strictEqual(normalizeServerUrl(input), expected, input)
    }
  })

  test('an address a client can connect to is kept as it is', () => {
    const kept = [
      'http://localhost:9123',
      'http://127.0.0.1:9123',
      'http://[::1]:9123',
      'https://example.com:9443',
      'http://192.168.1.20:9123'
    ]
    for (const url of kept) {
      assert.strictEqual(normalizeServerUrl(url), url)
    }
  })

  test('a missing scheme is http, and everything after the host and port is dropped', () => {
    assert.strictEqual(normalizeServerUrl('localhost:9123'), 'http://localhost:9123')
    assert.strictEqual(normalizeServerUrl('  http://localhost:9123/  '), 'http://localhost:9123')
    assert.strictEqual(normalizeServerUrl('http://user:secret@127.0.0.1:9123/x/y?z=1#top'), 'http://127.0.0.1:9123')
    assert.strictEqual(normalizeServerUrl('HTTP://LOCALHOST:9123'), 'http://localhost:9123')
  })

  test('an empty, malformed or non-http value is the default address', () => {
    for (const input of [undefined, null, '', '   ', 'ftp://example.com', 'file:///etc/hosts', 'http://', 'http://host:notaport']) {
      assert.strictEqual(normalizeServerUrl(input), DEFAULT_SERVER_URL, String(input))
    }
    assert.strictEqual(DEFAULT_SERVER_URL, 'http://localhost:8080')
  })
})
