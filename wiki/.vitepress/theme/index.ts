import DefaultTheme from 'vitepress/theme'
import type { Theme } from 'vitepress'

const LOCALE_STORAGE_KEY = 'rummo-wiki-locale'

function localeFromPath(path: string, base: string): 'zh' | 'en' {
  const normalizedBase = base.endsWith('/') ? base : `${base}/`
  const relative = path.startsWith(normalizedBase)
    ? path.slice(normalizedBase.length)
    : path.replace(/^\/+/, '')
  return relative === 'zh' || relative.startsWith('zh/') ? 'zh' : 'en'
}

export default {
  extends: DefaultTheme,
  enhanceApp({ router }) {
    if (typeof window === 'undefined') return

    const base = import.meta.env.BASE_URL ?? '/'
    let lastLocale = localeFromPath(router.route.path, base)
    const previousHook = router.onAfterRouteChange

    router.onAfterRouteChange = async (to) => {
      await previousHook?.(to)
      const nextLocale = localeFromPath(to, base)
      if (nextLocale !== lastLocale) {
        lastLocale = nextLocale
        try {
          window.localStorage.setItem(LOCALE_STORAGE_KEY, nextLocale)
        } catch {
          // Ignore storage errors in restricted browsing modes.
        }
      }
    }
  },
} satisfies Theme
