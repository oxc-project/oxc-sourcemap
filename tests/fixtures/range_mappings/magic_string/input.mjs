import { formatDate, clamp } from './utils';
import { createStore } from './store';

const DEBUG = process.env.NODE_ENV !== 'production';

export function createCounter(initial = 0, { min = 0, max = 100 } = {}) {
  const store = createStore({ count: clamp(initial, min, max) });
  console.debug('createCounter', initial);

  function increment(step = 1) {
    store.set('count', clamp(store.get('count') + step, min, max));
    console.debug('increment', store.get('count'));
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

function legacyHelper(value) {
  if (DEBUG) {
    console.warn('legacyHelper is deprecated');
  }
  return value * 2;
}

export const env = process.env.NODE_ENV;
export { legacyHelper };
