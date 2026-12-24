/*! counter v1.0.0 | MIT */
import { formatDate, clamp } from '/src/utils.js?v=1a2b3c';
import { createStore } from '/src/store.js?v=1a2b3c';

const DEBUG = "production" !== 'production';

export function createCounter(initial = 0, { min = 0, max = 100 } = {}) {
  const store = createStore({ count: clamp(initial, min, max) });

  function increment(step = 1) {
    store.set('count', clamp(store.get('count') + step, min, max));
  }

  function decrement(step = 1) {
    store.set('count', clamp(store.get('count') - step, min, max));
  }

  return {
    increment,
    decrement,
    get value() {
      return store.get('count');
    },
    toString() {
      return `Counter(${store.get('count')}) — ${formatDate(new Date())}`;
    },
  };
}

export const env = "production";
export { legacyHelper };
function legacyHelper(value) {
  if (DEBUG) {
    console.warn('legacyHelper is deprecated');
  }
  return value * 2;
}


if (import.meta.hot) import.meta.hot.accept();
