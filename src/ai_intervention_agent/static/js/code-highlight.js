;(function () {
  if (typeof Prism === 'undefined' || !Prism || !Prism.hooks) return

  const MAX_CODE_CHARS = 12000

  Prism.hooks.add('before-highlight', env => {
    if (env.code.length > MAX_CODE_CHARS) env.grammar = null
  })
})()
