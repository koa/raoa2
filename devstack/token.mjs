// A login token for the profile `local`: RS256, signed with $RAOA_DIR/jwt-private.pem. usage: node token.mjs <sub> <private key>
import crypto from 'node:crypto'; import fs from 'node:fs';
const b = o => Buffer.from(JSON.stringify(o)).toString('base64url');
const h = b({alg: 'RS256', typ: 'JWT'}), now = Math.floor(Date.now() / 1000);
const p = b({iss: 'https://accounts.google.com', sub: process.argv[2], exp: now + 86400, iat: now, name: 'Local Admin', email: 'admin@example.org', email_verified: true});
console.log(h + '.' + p + '.' + crypto.sign('RSA-SHA256', Buffer.from(h + '.' + p), fs.readFileSync(process.argv[3])).toString('base64url'));
