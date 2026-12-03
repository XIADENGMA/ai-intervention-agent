window.MathJax = {
  tex: {
    inlineMath: [
      ['$', '$'],
      ['\\(', '\\)']
    ],
    displayMath: [
      ['$$', '$$'],
      ['\\[', '\\]']
    ],
    processEscapes: true,
    processEnvironments: true,
    packages: { '[+]': ['ams', 'newcommand', 'configmacros'] },
    tags: 'ams',
    // Block macros that can link, restyle, or retarget the approval page.
    // The html extension (\href, \class, \style, \cssId) and \bbox (CSS in options)
    // can do that, so autoload skips them and \require cannot load them.
    autoload: { html: [], bbox: [] },
    require: { allow: { html: false, bbox: false } }
  },
  options: {
    skipHtmlTags: ['script', 'noscript', 'style', 'textarea', 'pre', 'code'],
    ignoreHtmlClass: 'tex2jax_ignore',
    processHtmlClass: 'tex2jax_process'
  },
  startup: {
    typeset: false,
    ready: () => {
      console.debug('MathJax loaded')
      MathJax.startup.defaultReady()
      if (window._mathJaxPendingElements) {
        const pendingElements = window._mathJaxPendingElements
        const pendingElementCount = pendingElements.length
        for (let index = 0; index < pendingElementCount; index += 1) {
          if (!(index in pendingElements)) continue
          const el = pendingElements[index]
          window._mathJaxTypeset(el)
        }
        window._mathJaxPendingElements = []
      }
    }
  }
}

window._mathJaxLoading = false
window._mathJaxLoaded = false
window._mathJaxPendingElements = []

window._mathJaxTypeset = function (element) {
  return MathJax.typesetPromise([element]).catch(error => {
    console.warn('MathJax render failed:', error)
    if (!element || typeof element.querySelectorAll !== 'function') return undefined
    const spans = element.querySelectorAll('.tex2jax_process')
    if (spans.length < 2) return undefined
    if (typeof MathJax.typesetClear === 'function') MathJax.typesetClear([element])
    let chain = Promise.resolve()
    for (let index = 0; index < spans.length; index += 1) {
      const span = spans[index]
      chain = chain.then(() =>
        MathJax.typesetPromise([span]).catch(spanError => {
          console.warn('MathJax render failed:', spanError)
          if (typeof MathJax.typesetClear === 'function') MathJax.typesetClear([span])
        })
      )
    }
    return chain
  })
}
