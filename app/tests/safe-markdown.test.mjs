import {after,before,test} from 'node:test';
import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';
import {createElement} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {createServer} from 'vite';

let server,SafeMarkdown;
before(async()=>{
 server=await createServer({configFile:false,root:fileURLToPath(new URL('..',import.meta.url)),logLevel:'error',appType:'custom',server:{middlewareMode:true,ws:false,watch:null},optimizeDeps:{noDiscovery:true}});
 ({SafeMarkdown}=await server.ssrLoadModule('/src/components/SafeMarkdown.tsx'));
});
after(()=>server?.close());
const html=props=>renderToStaticMarkup(createElement(SafeMarkdown,props));

// The vault screen draws again on every letter typed in search. Without memo
// each letter parsed the open SKILL.md again, about 0.1 s for a 200 KB file.
test('the preview is drawn again only when a prop changes',()=>{
 assert.equal(SafeMarkdown.$$typeof,Symbol.for('react.memo'));
 // No comparison of its own: React then compares every prop, also a later one.
 assert.equal(SafeMarkdown.compare,null);
});

test('the preview depends on its text alone and stays inert',()=>{
 const text='# عنوان\n\n<script>alert(1)</script>\n\nhttps://example.invalid/a [link](javascript:alert(2)) ![alt](x.png) ![](y.png)\n\n- [x] done\n\n| a |\n|---|\n| b |';
 const page=html({text});
 assert.equal(html({text}),page);
 assert.notEqual(html({text:text+'\n\nmore'}),page);
 assert.ok(page.startsWith('<div class="markdown" data-testid="safe-preview" dir="auto">'));
 assert.ok(page.includes('&lt;script&gt;'));
 assert.ok(page.includes('https://example.invalid/a'));
 assert.ok(page.includes('<code>javascript:alert(2)</code>'));
 assert.ok(page.includes('[alt]')&&page.includes('[image]'));
 assert.ok(page.includes('<td>b</td>'));
 for(const tag of ['<script','<a ','<img','<input'])assert.ok(!page.includes(tag),tag);
});
