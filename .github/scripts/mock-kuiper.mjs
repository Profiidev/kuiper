/*
 * A stand-in for the Kuiper webhook in the action test: answers 202 only to the expected
 * request, so a wrong request fails the step that sent it.
 */
import { createServer } from 'node:http';

const { EXPECT_APP, EXPECT_BODY, EXPECT_TOKEN } = process.env;

createServer((req, res) => {
  let body = '';
  req.on('data', (chunk) => (body += chunk));
  req.on('end', () => {
    const ok =
      req.method === 'POST' &&
      req.url === `/api/webhook/${EXPECT_APP}` &&
      req.headers.authorization === `Bearer ${EXPECT_TOKEN}` &&
      body === EXPECT_BODY;
    process.stdout.write(
      `${req.method} ${req.url} ${body} -> ${ok ? 202 : 400}\n`
    );
    res.writeHead(ok ? 202 : 400).end(ok ? '' : 'unexpected request');
  });
}).listen(18_742);
