const { test } = require("node:test");
const assert = require("node:assert/strict");
const { spawn, execFileSync } = require("node:child_process");
const { mkdtemp, realpath, writeFile, rm, symlink } = require("node:fs/promises");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { performance } = require("node:perf_hooks");
const { encode, createDecoder, createServer } = require("./server.cjs");

test("decodes fragmented multibyte content and rejects invalid framing", () => {
  const received=[];
  const decode=createDecoder(msg=>received.push(msg));
  const data=Buffer.concat([encode({text:"경계"}),encode({text:"next"})]);
  for(const byte of data) decode(Buffer.from([byte]));
  assert.deepEqual(received,[{text:"경계"},{text:"next"}]);
  assert.throws(()=>createDecoder(()=>{})(Buffer.from("Content-Length: 999999999\r\n\r\n")));
});

test("rejects a different initialization root",()=>{
  const messages=[];
  const root=resolve(__dirname);
  const server=createServer({root,run:()=>{throw new Error("must not scan")},send:msg=>messages.push(msg),exit() {}});
  server.receive({jsonrpc:"2.0",id:1,method:"initialize",params:{rootUri:pathToFileURL(resolve(root,"..")).href}});
  assert.equal(messages[0].error.code,-32602);
  server.dispose();
});

test("canonical save refreshes diagnostics for a symlink-opened document",{skip:process.platform==="win32"},async()=>{
  const root=await realpath(await mkdtemp(join(tmpdir(),"boundra-lsp-alias-")));
  const path=join(root,"source.ts");
  const alias=join(root,"alias.ts");
  await writeFile(path,"export {};\n");
  await symlink(path,alias);
  const messages=[];
  let scans=0;
  const server=createServer({root,run:async()=>({diagnostics:++scans===1?[{file:path,line:1,rule:"BR-001",message:"fixture",suggestion:"fix"}]:[],errors:[]}),send:msg=>messages.push(msg),exit(){},debounce:1});
  const send=(method,params,id)=>server.receive({jsonrpc:"2.0",method,params,...(id===undefined?{}:{id})});
  const wait=async predicate=>{const deadline=Date.now()+2000;while(!predicate()&&Date.now()<deadline)await new Promise(resolve=>setTimeout(resolve,5));assert.ok(predicate());};
  try {
    send("initialize",{rootUri:pathToFileURL(root).href},1);
    send("initialized",{});
    const uri=pathToFileURL(alias).href;
    send("textDocument/didOpen",{textDocument:{uri}});
    await wait(()=>messages.some(msg=>msg.method==="textDocument/publishDiagnostics"&&msg.params.uri===uri&&msg.params.diagnostics.length===1));
    send("textDocument/didSave",{textDocument:{uri:pathToFileURL(path).href}});
    await wait(()=>messages.some(msg=>msg.method==="textDocument/publishDiagnostics"&&msg.params.uri===uri&&msg.params.diagnostics.length===0));
  } finally {server.dispose();await rm(root,{recursive:true,force:true});}
});

test("native CLI document lifecycle and real stdio latency",{skip:!process.env.BOUNDRA_CLI_PATH,timeout:30000},async t=>{
  const root=await realpath(await mkdtemp(join(tmpdir(),"boundra-lsp-")));
  const cli=resolve(process.env.BOUNDRA_CLI_PATH);
  const native=(...args)=>execFileSync(cli,args,{cwd:root,encoding:"utf8"});
  const messages=[];
  let child;
  try {
    native("init","--name","lsp-fixture"); native("create-domain","order");
    const path=join(root,"domains/order/client/a.ts");
    await writeFile(path,"import '../server/public';\n");
    const uri=pathToFileURL(path).href;
    child=spawn(process.execPath,[join(__dirname,"server.cjs"),"--root",root,"--cli",cli],{stdio:["pipe","pipe","pipe"]});
    child.stdout.on("data",createDecoder(msg=>messages.push(msg)));
    const send=(method,params,id)=>child.stdin.write(encode({jsonrpc:"2.0",method,params,...(id===undefined?{}:{id})}));
    const take=async predicate=>{
      const deadline=performance.now()+10000;
      while(performance.now()<deadline){const index=messages.findIndex(predicate);if(index>=0)return messages.splice(index,1)[0];await new Promise(resolve=>setTimeout(resolve,10));}
      throw new Error(`missing LSP response; received ${JSON.stringify(messages)}`);
    };
    send("initialize",{rootUri:pathToFileURL(root).href,capabilities:{}},1);
    assert.equal((await take(msg=>msg.id===1)).result.capabilities.textDocumentSync.change,0);
    send("initialized",{});
    const started=performance.now();
    send("textDocument/didOpen",{textDocument:{uri,languageId:"typescript",version:1,text:"import '../server/public';"}});
    const diagnostic=await take(msg=>msg.method==="textDocument/publishDiagnostics"&&msg.params.diagnostics.length>0);
    assert.equal(diagnostic.params.diagnostics[0].code,"BR-001");
    assert.equal(diagnostic.params.diagnostics[0].range.start.line,0);
    t.diagnostic(`initial diagnostic: ${Math.round(performance.now()-started)} ms`);
    await writeFile(path,"export {};\n");
    const saved=performance.now();
    send("textDocument/didSave",{textDocument:{uri}});
    await take(msg=>msg.method==="textDocument/publishDiagnostics"&&msg.params.diagnostics.length===0);
    t.diagnostic(`save-to-clear diagnostic: ${Math.round(performance.now()-saved)} ms`);
    send("textDocument/didClose",{textDocument:{uri}});
    await take(msg=>msg.method==="textDocument/publishDiagnostics"&&msg.params.diagnostics.length===0);
    send("shutdown",null,2);
    assert.equal((await take(msg=>msg.id===2)).result,null);
    const exited=new Promise((resolve,reject)=>{child.once("exit",resolve);child.once("error",reject);});
    send("exit"); child.stdin.end(); assert.equal(await exited,0);
  } finally { if(child&&!child.killed&&child.exitCode===null) child.kill(); await rm(root,{recursive:true,force:true}); }
});

test("closing a removed symlink preserves diagnostics for the other open URI", {
  skip: process.platform === "win32",
  timeout: 5000,
}, async () => {
  const root = await realpath(await mkdtemp(join(tmpdir(), "boundra-lsp-two-uris-")));
  const path = join(root, "source.ts");
  const alias = join(root, "alias.ts");
  const sourceUri = pathToFileURL(path).href;
  const aliasUri = pathToFileURL(alias).href;
  const publications = [];
  let scans = 0;
  const server = createServer({
    root,
    async run() {
      const diagnostics = ++scans === 1
        ? [{ file: path, line: 1, rule: "BR-001", message: "fixture", suggestion: "fix" }]
        : [];
      return { diagnostics, errors: [] };
    },
    send(message) {
      if (message.method === "textDocument/publishDiagnostics") publications.push(message.params);
    },
    exit() {},
    debounce: 1,
  });
  const receive = (method, params, id) => server.receive({ jsonrpc: "2.0", method, params, id });
  async function waitFor(count) {
    const deadline = performance.now() + 2000;
    while (publications.length < count && performance.now() < deadline) {
      await new Promise(resolve => setTimeout(resolve, 5));
    }
    assert.equal(publications.length, count);
  }

  try {
    await writeFile(path, "export {};\n");
    await symlink(path, alias);
    receive("initialize", { rootUri: pathToFileURL(root).href }, 1);
    receive("initialized", {});
    receive("textDocument/didOpen", { textDocument: { uri: sourceUri } });
    receive("textDocument/didOpen", { textDocument: { uri: aliasUri } });
    await waitFor(2);
    assert.deepEqual(publications.map(item => item.uri), [sourceUri, aliasUri]);
    assert.deepEqual(publications.map(item => item.diagnostics[0].code), ["BR-001", "BR-001"]);

    await rm(alias);
    receive("textDocument/didClose", { textDocument: { uri: aliasUri } });
    assert.deepEqual(publications[2], { uri: aliasUri, diagnostics: [] });
    receive("textDocument/didSave", { textDocument: { uri: sourceUri } });
    await waitFor(4);
    assert.deepEqual(publications[3], { uri: sourceUri, diagnostics: [] });
  } finally {
    server.dispose();
    await rm(root, { recursive: true, force: true });
  }
});

test("superseded and shutdown scans cannot republish diagnostics", {
  skip: process.platform === "win32",
  timeout: 5000,
}, async () => {
  const root = await realpath(await mkdtemp(join(tmpdir(), "boundra-lsp-supersede-")));
  const path = join(root, "source.ts");
  const alias = join(root, "alias.ts");
  const sourceUri = pathToFileURL(path).href;
  const aliasUri = pathToFileURL(alias).href;
  const scans = Array.from({ length: 3 }, () => ({
    started: Promise.withResolvers(),
    result: Promise.withResolvers(),
  }));
  const published = Promise.withResolvers();
  const publications = [];
  let scanIndex = 0;
  const server = createServer({
    root,
    run(signal) {
      const scan = scans[scanIndex++];
      scan.started.resolve(signal);
      return scan.result.promise;
    },
    send(message) {
      if (message.method !== "textDocument/publishDiagnostics") return;
      publications.push(message.params);
      if (message.params.uri === sourceUri) published.resolve();
    },
    exit() {},
    debounce: 1,
  });
  const receive = (method, params, id) => server.receive({ jsonrpc: "2.0", method, params, id });
  const diagnostic = { file: path, line: 1, rule: "BR-001", message: "current", suggestion: "fix" };

  try {
    await writeFile(path, "export {};\n");
    await symlink(path, alias);
    receive("initialize", { rootUri: pathToFileURL(root).href }, 1);
    receive("initialized", {});
    receive("textDocument/didOpen", { textDocument: { uri: sourceUri } });
    receive("textDocument/didOpen", { textDocument: { uri: aliasUri } });
    const superseded = await scans[0].started.promise;

    receive("textDocument/didClose", { textDocument: { uri: aliasUri } });
    receive("textDocument/didSave", { textDocument: { uri: sourceUri } });
    assert.equal(superseded.aborted, true);
    await scans[1].started.promise;
    scans[1].result.resolve({ diagnostics: [diagnostic], errors: [] });
    await published.promise;

    scans[0].result.resolve({ diagnostics: [], errors: [] });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(publications.length, 2);
    assert.deepEqual(publications[0], { uri: aliasUri, diagnostics: [] });
    assert.equal(publications[1].uri, sourceUri);
    assert.equal(publications[1].diagnostics[0].message, "current\nfix");

    receive("textDocument/didSave", { textDocument: { uri: sourceUri } });
    const interrupted = await scans[2].started.promise;
    receive("shutdown", null, 2);
    assert.equal(interrupted.aborted, true);
    scans[2].result.resolve({ diagnostics: [], errors: [] });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(publications.length, 2);
  } finally {
    server.dispose();
    await rm(root, { recursive: true, force: true });
  }
});
