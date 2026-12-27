// Dev server only: RELEASE_FIXTURE=<name> answers /api/latest-release from
// test/fixtures/<name>.json, and with an error when there is no such file.
import { readFile } from 'node:fs/promises';
import type { Plugin } from 'vite';

export function releaseFixture(name: string | undefined): Plugin {
  return {
    name: 'release-fixture',
    apply: 'serve',
    configureServer(server) {
      if (!name) return;
      server.middlewares.use('/api/latest-release', (_request, response) => {
        readFile(new URL(`../test/fixtures/${name}.json`, import.meta.url)).then(
          (body) => {
            response.setHeader('Content-Type', 'application/json');
            response.end(body);
          },
          () => {
            response.statusCode = 503;
            response.end('{}');
          },
        );
      });
    },
  };
}
