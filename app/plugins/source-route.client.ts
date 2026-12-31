import type { Source } from '~/composables/useHistory';
import { sameSource, sourceOfQuery, sourceQuery } from '~/utils/sourceRoute';

// Keeps the source that is shown and the address of the messages page in step (utils/sourceRoute.ts),
// so that back and forward in the title bar walk through the sources that were looked at, as they do
// through the pages.
export default defineNuxtPlugin(() => {
  const router = useRouter();
  const sources = useSources();
  const { source } = useHistory();

  /** Whether a source is still there: a topic or a server may have been removed since it was shown. */
  function exists(wanted: Source) {
    if (!sources.loaded.value) return true;
    if (wanted.kind === 'server') return !!sources.serverOf(wanted.serverId);
    if (wanted.kind === 'subscription') return !!sources.subscriptionOf(wanted.subscriptionId);
    return true;
  }

  // The address leads: arriving at one that names a source shows that source.
  router.afterEach((to, _from, failure) => {
    if (failure || to.path !== '/') return;
    const named = sourceOfQuery(to.query);
    // An address that names none (a plain link to the messages) is given what is shown; one that
    // names a source that is gone is given everything.
    if (!named) return void router.replace({ path: '/', query: sourceQuery(source.value) });
    if (!exists(named)) return void router.replace({ path: '/', query: sourceQuery({ kind: 'all' }) });
    if (!sameSource(named, source.value)) source.value = named;
  });

  // Whatever else changes what is shown (a notification that was pressed, a topic that was removed)
  // is a step of its own, which back returns from.
  watch(
    () => JSON.stringify(sourceQuery(source.value)),
    () => {
      const route = router.currentRoute.value;
      if (route.path !== '/') return;
      const named = sourceOfQuery(route.query);
      if (named && sameSource(named, source.value)) return;
      const query = sourceQuery(source.value);
      // An address that names no source yet is not a place to return to.
      void (named ? router.push({ path: '/', query }) : router.replace({ path: '/', query }));
    }
  );
});
