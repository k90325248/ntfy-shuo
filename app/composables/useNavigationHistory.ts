/**
 * Going back and forward among the pages that were shown, for the buttons of the title bar. Where
 * there is to go is in the state the router keeps in the browser's history.
 */
export function useNavigationHistory() {
  const router = useRouter();
  const places = shallowRef<{ back?: unknown; forward?: unknown }>({});
  /** A move is under way: the buttons wait for it. */
  const moving = ref(false);

  function sync() {
    const { back, forward } = router.options.history.state;
    places.value = { back, forward };
  }
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** Once the browser has settled where it is: a move that was refused puts the position back. */
  function syncSoon() {
    clearTimeout(timer);
    timer = setTimeout(sync, 0);
  }

  // The first-run guide is left for good: it is not a page to return to.
  const reachable = (place: unknown) => typeof place === 'string' && !place.startsWith('/welcome');
  const canBack = computed(() => !moving.value && reachable(places.value.back));
  const canForward = computed(() => !moving.value && reachable(places.value.forward));

  function arrived() {
    moving.value = false;
    sync();
    syncSoon();
  }
  const stopAfterEach = router.afterEach(arrived);
  const stopOnError = router.onError(arrived);
  onMounted(() => {
    sync();
    window.addEventListener('popstate', syncSoon);
  });
  onScopeDispose(() => {
    clearTimeout(timer);
    stopAfterEach();
    stopOnError();
    window.removeEventListener('popstate', syncSoon);
  });

  function back() {
    if (!canBack.value) return;
    moving.value = true;
    router.back();
  }
  function forward() {
    if (!canForward.value) return;
    moving.value = true;
    router.forward();
  }

  return { canBack, canForward, back, forward };
}
