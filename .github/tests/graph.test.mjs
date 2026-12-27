import { test } from 'node:test';
import assert from 'node:assert/strict';
import { writeFileSync, mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { graph, workflows, digest, root, expression, expand } from '../workflow-graph.mjs';
import { policyOutputs } from '../workflow-outputs.mjs';
import { history, event, invoke } from './history.mjs';
const contextSource=readFileSync(new URL('./workflows.rs',import.meta.url),'utf8').match(/const PR_CONTEXTS:[\s\S]*?= &\[([\s\S]*?)\];/);
assert.ok(contextSource,'workflows.rs declares the protected context authority');
const contexts=[...contextSource[1].matchAll(/"([^"\n]+)"/g)].map(match=>match[1]);

const classes = [
  ['pr-opened','pull_request','opened'],['pr-synchronize','pull_request','synchronize'],['pr-reopened','pull_request','reopened'],
  ['base-push','push'],['release-pr-merge','push'],['release-tag','push'],['release-published','release','published'],
  ['downstream','workflow_run','completed'],['repository-dispatch','repository_dispatch'],['schedule','schedule'],
  ['manual-default','workflow_dispatch'],['manual-opt-in','workflow_dispatch']
];
test('actual workflow call graph, matrices, event fan-out and required names record scheduling telemetry',()=>{
  const docs = workflows(); const scenarios = [];
  for(const diff of ['source','version-only','dependency']) {
    const h = history();
    try {
      let paths;
      if(diff==='source') { paths=['src/lib.rs']; writeFileSync(join(h.dir,'src.rs'),'pub fn changed() {}'); }
      if(diff==='version-only') { paths=['Cargo.toml','Cargo.lock','CHANGELOG.md']; writeFileSync(join(h.dir,'Cargo.toml'),h.manifest.replace('version = "1.0.0"','version = "1.0.1"'));writeFileSync(join(h.dir,'Cargo.lock'),h.lock.replace('version = "1.0.0"','version = "1.0.1"')); }
      if(diff==='dependency') { paths=['Cargo.toml']; writeFileSync(join(h.dir,'Cargo.toml'),h.manifest.replace('llmlint = "2.0.0"','llmlint = "2.0.1"')); }
      h.git('add','.');h.git('commit','-m',diff);
      for(const fork of [false,true]) for(const [id,eventName,action] of classes) for(const publishCrate of [false,true]) for(const publishPypi of [false,true]) {
        const payload = event(fork,diff==='source'?'feature/change':'release-plz-2026'); payload.action=action;
        payload.workflow_run={name:'Release',head_sha:'exact-head',conclusion:'success'};
        const decision = invoke(h,payload,eventName);
        const scenario = {id:`${id}/${diff}/${fork?'fork':'same'}/crate-${publishCrate}/pypi-${publishPypi}`,class:id,eventName,event:payload,paths,diff,fork,publishCrate,publishPypi,diagnostic:id==='manual-opt-in',tag:id==='release-tag'||id==='release-published'?'v1.0.1':undefined,...decision};
        scenario.base=h.base;scenario.head='HEAD';scenario.cwd=h.dir;scenario.policyOutputs=policyOutputs(docs['ci.yml'],scenario,h.dir);
        const rows = graph(scenario,docs); scenarios.push({...scenario,rows});
        if(eventName==='workflow_dispatch') assert.deepEqual(rows.filter(r=>r.macos).map(r=>r.job),id==='manual-opt-in'?['macos']:[],scenario.id);
        if(eventName==='release') {
          for(const [job,active] of [['publish-crate',publishCrate],['verify-crate',publishCrate],['publish-pypi',publishPypi],['verify-pypi',publishPypi]]) assert.equal(rows.find(r=>r.workflow==='release.yml'&&r.job===job).result,active?'success':'skipped',`${scenario.id}: ${job}`);
        }
        if(eventName==='pull_request') {
          for(const ctx of contexts) assert.equal(rows.filter(r=>r.name===ctx).length,1,`${scenario.id}: missing/duplicate ${ctx}`);
          assert.equal(rows.find(r=>r.job==='macos').result,decision.macosRequired?'success':'skipped');
          for(const ctx of ['cross (macos-latest)','install (macos-latest)']) {
            const carrier = rows.find(r=>r.name===ctx);assert.equal(carrier.runner,'ubuntu-latest');assert.equal(carrier.result,'success');
            assert.deepEqual(carrier.needs,['policy','gate','macos']);
          }
        }
        if(eventName==='push'||['schedule','workflow_run','repository_dispatch'].includes(eventName)||id==='manual-default') assert.ok(rows.every(r=>!r.macos),scenario.id);
        for(const row of rows.filter(r=>r.macos)) assert.ok((row.workflow==='ci.yml'&&(eventName==='pull_request'||id==='manual-opt-in'))||(row.workflow==='release.yml'&&eventName==='release'),JSON.stringify(row));
      }
    } finally {h.close();}
  }
  const lifecycles = [];
  const derived = [];
  for(const fork of [false,true]) for(const publishCrate of [false,true]) for(const publishPypi of [false,true]) {
    const pick=(cls,diff,ownership=fork)=>scenarios.find(s=>s.class===cls&&s.diff===diff&&s.fork===ownership&&s.publishCrate===publishCrate&&s.publishPypi===publishPypi);
    const chain=[pick('pr-synchronize','source'),pick('base-push','source'),pick('pr-opened','version-only',false),pick('release-pr-merge','version-only',false),pick('release-tag','version-only',false),pick('release-published','version-only',false)];
    const closures=[chain[0],chain[2]].map(s=>{
      const scenario={...s,id:`${s.id}/merged-closure`,event:{...s.event,action:'closed'},policyOutputs:undefined,cwd:undefined};
      return {...scenario,rows:graph(scenario,docs)};
    });
    const downstream=[];
    function completed(s, ancestors=[]) {
      for(const workflow of [...new Set(s.rows.map(r=>r.workflow))]) {
        if(ancestors.includes(workflow))throw new Error(`cyclic workflow_run fan-out: ${[...ancestors,workflow].join(' -> ')}`);
        const scenario={...s,id:`${s.id}/completed/${workflow}`,class:'downstream',eventName:'workflow_run',tag:undefined,policyOutputs:undefined,cwd:undefined,event:{workflow_run:{name:docs[workflow].name,head_sha:s.head??'exact-head',head_branch:s.tag??s.branch??'main',conclusion:'success'},action:'completed'}};
        const next={...scenario,rows:graph(scenario,docs)};
        downstream.push(next);
        if(next.rows.length)completed(next,[...ancestors,workflow]);
      }
    }
    [...chain,...closures].forEach(s=>completed(s));
    derived.push(...closures,...downstream);
    const runs=[...chain,...closures,...downstream].flatMap(s=>Object.keys(docs).map(workflow=>({event:s.id,workflow,jobs:s.rows.filter(r=>r.workflow===workflow&&r.macos)}))).filter(r=>r.jobs.length);
    lifecycles.push({fork,publishCrate,publishPypi,runs,macosRuns:runs.length});
  }
  const perRun=[...scenarios,...derived].flatMap(s=>Object.keys(docs).map(workflow=>({event:s.id,workflow,jobs:s.rows.filter(r=>r.workflow===workflow&&r.macos)})));
  const telemetry={schemaVersion:1,sourceDigest:digest(),scenarios,derived,lifecycles,perRun,jobsPerRun:Math.max(...perRun.map(r=>r.jobs.length)),runsPerChange:Math.max(...lifecycles.map(l=>l.macosRuns))};
  mkdirSync(new URL('.github/.telemetry/',root),{recursive:true});writeFileSync(new URL('.github/.telemetry/macos-policy.json',root),JSON.stringify(telemetry,null,2));
});
test('unsupported runners, reusable calls and matrix expressions fail explicitly',()=>{
  const s={id:'test',eventName:'pull_request',event:event(),paths:['src/lib.rs'],macosRequired:true};
  for(const job of [{'runs-on':'${{ mystery.runner }}'},{uses:'owner/repo/.github/workflows/unknown.yml@v1'},{'runs-on':'ubuntu-latest',strategy:{matrix:{os:'${{ needs.missing.outputs.matrix }}'}}}]) assert.throws(()=>graph(s,{'unknown.yml':{on:{pull_request:null},jobs:{unknown:job}}}),/unresolved|context|Unrecognized/i);
});
test('forged, mixed, unknown-input and ordinary fork PRs route through the actual Mac job',()=>{
  const h=history();
  try {
    writeFileSync(join(h.dir,'Cargo.toml'),h.manifest.replace('version = "1.0.0"','version = "1.0.1"'));
    writeFileSync(join(h.dir,'source.rs'),'fn new_behavior() {}');h.git('add','.');h.git('commit','-m','mixed release');
    for(const payload of [event(),event(true),event(false,'feature/forged'),null]) {
      const decision=invoke(h,payload);
      assert.equal(decision.macosRequired,true);
      const rows=graph({id:'untrusted-pr',eventName:'pull_request',event:payload??{action:'synchronize'},paths:['Cargo.toml','source.rs'],base:h.base,head:'HEAD',cwd:h.dir,...decision});
      assert.equal(rows.find(r=>r.job==='macos').result,'success');
    }
  } finally {h.close();}
});
test('release artifact transfers stay on the exact tagged run and wait for their producers',()=>{
  const docs=workflows(); const release=docs['release.yml'].jobs;
  const ran=(tag,workflow)=>graph({id:`release-contract/${tag}`,eventName:'release',event:{action:'published'},paths:[],tag,publish:true,macosRequired:false}).filter(r=>r.workflow===workflow);
  const rows=ran('v1.0.1','release.yml');
  for(const workflowRows of [rows,ran('llmlint-test-v0.1.1','release-llmlint-test.yml')]) {
    assert.ok(workflowRows.length&&workflowRows.every(r=>r.result==='success'),JSON.stringify(workflowRows.map(r=>[r.job,r.result])));
    const uploads=workflowRows.flatMap(r=>r.artifacts.filter(a=>a.action.startsWith('actions/upload-artifact@')).map(a=>({row:r,artifact:a})));
    for(const row of workflowRows) for(const a of row.artifacts.filter(a=>a.action.startsWith('actions/download-artifact@'))) {
      assert.equal(a['run-id'],undefined,'release artifacts must come from this exact tagged run');
      const candidates=uploads.filter(u=>u.artifact.name===a.name||(/^[\w-]+-\*$/.test(a.pattern??'')&&u.artifact.name.startsWith(a.pattern.slice(0,-1))));
      assert.ok(candidates.length,`no producer for ${a.name??a.pattern}`);
      for(const u of candidates) assert.ok(row.needs.includes(u.row.job),`${row.job} must need ${u.row.job}`);
    }
  }
  const steps=release.darwin.steps;
  const build=steps.findIndex(s=>s.run==='bash scripts/release-darwin.sh dist');
  const attest=steps.findIndex(s=>s.uses?.startsWith('actions/attest-build-provenance@'));
  const upload=steps.findIndex(s=>s.uses?.startsWith('actions/upload-artifact@'));
  assert.ok(build>=0&&attest>build&&upload>attest);
  assert.equal(steps[attest].with['subject-path'],'dist/*.tar.gz');
  assert.ok(steps[upload].with.path.includes('dist/*.sha256'));
  assert.ok(steps[upload].with.path.includes('dist/*.sigstore.json'));
  for(const id of ['upload-darwin','publish-pypi','publish-crate']) assert.equal(release[id]['runs-on'],'ubuntu-latest');
  const darwin=rows.find(r=>r.job==='darwin');assert.deepEqual(darwin.targets,['aarch64-apple-darwin']);assert.ok(darwin.macos);
});
test('matrix exclusions, include merging and filtered event routing cannot silently undercount',()=>{
  const scenario={id:'filters',eventName:'push',event:{},paths:['src/lib.rs'],branch:'main'};
  const doc={on:{push:{branches:['main'],paths:['src/**']}},jobs:{build:{'runs-on':'${{ matrix.os }}',strategy:{matrix:{os:['macos-latest','ubuntu-latest'],mode:['debug','release'],exclude:[{os:'macos-latest',mode:'debug'}],include:[{os:'macos-latest',mode:'release',target:'aarch64-apple-darwin'},{os:'windows-latest',mode:'release'}]}}}}};
  const rows=graph(scenario,{'filters.yml':doc});assert.equal(rows.length,4);assert.equal(rows.filter(r=>r.macos).length,1);assert.equal(rows.find(r=>r.macos).target,'aarch64-apple-darwin');
  for(const config of [{branches:['other']},{'branches-ignore':['main']},{paths:['docs/**']},{'paths-ignore':['src/**']},{tags:['v*']}]) assert.equal(graph({...scenario,tag:config.tags?'wrong-tag':undefined},{'filtered.yml':{...doc,on:{push:config}}}).length,0);
  assert.equal(graph({...scenario,tag:'v1.0.0'},{'tags.yml':{...doc,on:{push:{tags:['v*']}}}}).length,rows.length);
  assert.equal(graph({...scenario,eventName:'workflow_run',event:{action:'completed',workflow_run:{name:'wrong'}}},{'fanout.yml':{...doc,on:{workflow_run:{workflows:['Release'],types:['completed']}}}}).length,0);
});
test('unsupported triggers fail and dispatch/tag filters are honored',()=>{
  const job={jobs:{job:{'runs-on':'macos-latest'}}};
  const s={id:'filter-contract',eventName:'push',event:{},paths:['src/lib.rs'],tag:'v1.0.0'};
  assert.equal(graph(s,{'filtered.yml':{...job,on:{push:{'tags-ignore':['v*']}}}}).length,0);
  assert.equal(graph({...s,tag:undefined},{'filtered.yml':{...job,on:{push:{tags:['v*']}}}}).length,0);
  assert.equal(graph({...s,eventName:'repository_dispatch',event:{action:'wrong'}},{'filtered.yml':{...job,on:{repository_dispatch:{types:['smoke']}}}}).length,0);
  assert.throws(()=>graph(s,{'unknown.yml':{...job,on:{push:{unknown_filter:true}}}}),/unsupported trigger/);
});
test('merge closures use real default PR types and forwarded visual-docs cleanup only',()=>{
  const rows=graph({id:'merge-closure',eventName:'pull_request',event:{...event(),action:'closed'},paths:['src/lib.rs']});
  assert.ok(rows.every(r=>r.workflow!=='ci.yml'));
  assert.ok(rows.some(r=>r.workflow==='visual-docs.yml'&&r.job.endsWith('cleanup-preview')));
  assert.ok(rows.every(r=>!r.macos));
});
test('unsupported Actions globs refuse measurement instead of treating them as literals',()=>{
  const scenario={id:'unsupported-glob',eventName:'push',event:{},paths:['src/lib.rs']};
  for(const pattern of ['!src/**','src/?oo.rs','src/[ab].rs','**/file.rs','src/{a,b}.rs']) assert.throws(()=>graph(scenario,{'unsupported.yml':{on:{push:{paths:[pattern]}},jobs:{job:{'runs-on':'macos-latest'}}}}),/unsupported Actions glob/);
});
test('unmodeled workflow trigger declarations fail before scenario filtering',()=>{
  const scenario={id:'ordinary',eventName:'pull_request',event:event(),paths:['src/lib.rs']};
  for(const trigger of ['pull_request_target','merge_group'])assert.throws(()=>graph(scenario,{'unmodeled.yml':{on:{[trigger]:null},jobs:{mac:{'runs-on':'macos-latest'}}}}),/unsupported workflow trigger/);
});
// Authenticated Claude execution needs hosted credentials and incurs model cost;
// offline routing proof evaluates the production conditions with Actions' evaluator.
test('production Mac live steps retain canonical-repository and fork auth routing',()=>{
  const steps=workflows()['ci.yml'].jobs.macos.steps;
  const live=steps.find(s=>s.name==='Live e2e against the real claude-code harness');
  const install=steps.find(s=>s.name==='Install live harnesses');
  const node=steps.find(s=>s.uses?.startsWith('actions/setup-node@'));
  assert.equal(live.run,'just live-claude');
  assert.match(install.run,/oneharness --version/);assert.match(install.run,/@anthropic-ai\/claude-code/);
  assert.equal(live.env.CLAUDE_CODE_OAUTH_TOKEN,'${{ secrets.CLAUDE_CODE_OAUTH_TOKEN }}');
  assert.equal(live.env.ANTHROPIC_API_KEY,'${{ secrets.ANTHROPIC_API_KEY }}');
  for(const step of [node,install,live]) {
    assert.ok(step?.if);
    for(const [repository,fork,allowed] of [['nickderobertis/llmlint',false,true],['nickderobertis/llmlint',true,false],['fork/llmlint',false,false]]) {
      const payload=event(fork);
      for(const live of ['true','false']) {
        const ctx={github:{repository,event_name:'pull_request',event:payload},needs:{policy:{outputs:{live}}}};
        assert.equal(expression(step.if,ctx),allowed&&live==='true',`${step.name??step.uses}: ${repository}/${fork}/live=${live}`);
      }
    }
  }
});

test('malformed event configurations fail rather than producing telemetry',()=>{
  for(const [eventName,config] of [['pull_request',[]],['push',false],['push',0],['push',''],['push',['main']],['release',{types:'published'}],['pull_request',{types:[false]}],['schedule',[{cron:42}]]]) {
    assert.throws(()=>graph({id:'malformed',eventName,event:event(),paths:['src/lib.rs']},{'invalid.yml':{on:{[eventName]:config},jobs:{mac:{'runs-on':'macos-latest'}}}}),/(invalid|unsupported) trigger/);
  }
});

test('actual reusable workflow contract rejects unknown, missing and wrongly typed inputs',()=>{
  const original=workflows()['visual-docs.yml'];
  const job=Object.values(original.jobs).find(job=>job.uses);
  for(const mutation of [input=>({...input,unknown:true}),input=>{delete input['capture-command'];return input;},input=>({...input,verify:'true'})]) {
    const doc=structuredClone(original);const changed=Object.values(doc.jobs).find(job=>job.uses);
    changed.with=mutation(structuredClone(job.with));
    assert.throws(()=>graph({id:'invalid-input',eventName:'pull_request',event:event(),paths:['src/lib.rs']},{'visual-docs.yml':doc}),/reusable input/);
  }
});

test('matrix mappings reject arrays and falsy scalar values',()=>{
  for(const matrix of [[],[{}],false,0,'']) assert.throws(()=>expand(matrix,{}),/unresolved matrix/);
});
// The npm jobs as GitHub's own expression evaluator gates them (release.rs
// holds the same gating, event by event, with its own model): build-npm always
// runs on a release, publish-npm only with NPM_TOKEN, and verify-npm (both
// lanes) and release.yml's recovery dispatch only once publish-npm reports it
// published.
test('npm publishing self-activates on NPM_TOKEN, and verification follows only a publish',()=>{
  const docs=workflows();
  for (const [tag,workflow,dispatch] of [['v1.0.1','release.yml',true],['llmlint-test-v0.1.1','release-llmlint-test.yml',false]]) {
    for (const publishNpm of [false,true]) for (const npmPublished of [false,true]) {
      const rows=graph({id:`npm/${tag}/${publishNpm}/${npmPublished}`,eventName:'release',event:{action:'published'},paths:[],tag,publish:true,publishNpm,npmPublished,macosRequired:false},docs).filter(r=>r.workflow===workflow);
      const results=(job)=>rows.filter(r=>r.job===job).map(r=>r.result);
      const verified=publishNpm&&npmPublished;
      assert.deepEqual(results('build-npm'),['success'],`${workflow} ${publishNpm}/${npmPublished}`);
      assert.deepEqual(results('publish-npm'),[publishNpm?'success':'skipped'],`${workflow} ${publishNpm}/${npmPublished}`);
      assert.deepEqual(results('verify-npm'),verified?['success','success']:['skipped','skipped'],`${workflow} ${publishNpm}/${npmPublished}`);
      if (verified) assert.deepEqual(rows.filter(r=>r.job==='verify-npm').map(r=>r.runner).sort(),['ubuntu-latest','windows-latest']);
      assert.deepEqual(results('dispatch-test-npm'),dispatch?[verified?'success':'skipped']:[],`${workflow} ${publishNpm}/${npmPublished}`);
    }
  }
});
// Each SDK follows the program it runs onto its registry, and where that was not
// published, or the wheel has no token, it is skipped and nothing fails for it.
test('each SDK is published only after its own program is, a wheel only with PYPI_TOKEN, and both are always built',()=>{
  const docs=workflows();
  for (const [tag,workflow] of [['v1.0.1','release.yml'],['llmlint-test-v0.1.1','release-llmlint-test.yml']]) {
    for (const publishNpm of [false,true]) for (const npmPublished of new Set([false,publishNpm])) for (const publishPypi of [false,true]) for (const publishSdkPypi of [false,true]) {
      const id=`sdks/${tag}/${publishNpm}/${npmPublished}/${publishPypi}/${publishSdkPypi}`;
      const rows=graph({id,eventName:'release',event:{action:'published'},paths:[],tag,publish:true,publishNpm,npmPublished,publishPypi,publishSdkPypi,macosRequired:false},docs).filter(r=>r.workflow===workflow);
      const results=(job)=>[...new Set(rows.filter(r=>r.job===job).map(r=>r.result))];
      assert.deepEqual(results('build-sdks'),['success'],id);
      for (const job of ['publish-sdk-npm','verify-sdk-npm']) assert.deepEqual(results(job),[npmPublished?'success':'skipped'],`${id}: ${job}`);
      for (const job of ['publish-sdk-pypi','verify-sdk-pypi']) assert.deepEqual(results(job),[publishPypi&&publishSdkPypi?'success':'skipped'],`${id}: ${job}`);
      assert.ok(rows.every(r=>r.result!=='failure'),id);
    }
  }
});
// Where the program fails to install from its registry, no SDK follows it there.
test('an SDK is not published after a program that failed its verification',()=>{
  const docs=workflows();
  for (const [tag,workflow] of [['v1.0.1','release.yml'],['llmlint-test-v0.1.1','release-llmlint-test.yml']]) for (const kind of ['npm','pypi']) {
    const conclusions={[workflow]:{[`verify-${kind}`]:'failure'}};
    const rows=graph({id:`sdks/${tag}/unverified-${kind}`,eventName:'release',event:{action:'published'},paths:[],tag,publish:true,conclusions,macosRequired:false},docs).filter(r=>r.workflow===workflow);
    assert.deepEqual(rows.filter(r=>r.job===`publish-sdk-${kind}`).map(r=>r.result),['skipped'],`${tag} ${kind}`);
  }
});
// The UI's three packages follow everything of llmlint's and the SDKs', so whatever goes
// wrong with one of them, those are published, the other two still are, and the release is
// marked failed by a job of its own.
const UI=['publish-ui-npm','publish-ui-crate','publish-ui-pypi'];
const LLMLINT=['publish-crate','publish-pypi','publish-npm','publish-sdk-npm','publish-sdk-pypi'];
function released(id,options={},failed=[]){
  const conclusions={'release.yml':Object.fromEntries(failed.map(job=>[job,'failure']))};
  const rows=graph({id:`ui/${id}`,eventName:'release',event:{action:'published'},paths:[],tag:'v1.0.1',publish:true,publishPypi:true,macosRequired:false,conclusions,...options}).filter(r=>r.workflow==='release.yml');
  return {of:(jobs)=>jobs.map(job=>[...new Set(rows.filter(r=>r.job===job).map(r=>r.result))].join()),failed:rows.some(r=>r.result==='failure'),needs:(job)=>rows.find(r=>r.job===job).needs};
}
const all=(result,jobs)=>jobs.map(()=>result);
test('the UI is published after everything of llmlint\'s, and a failure of one of its packages touches no other',()=>{
  const whole=released('whole');
  assert.deepEqual([whole.of(LLMLINT),whole.of(UI),whole.failed],[all('success',LLMLINT),all('success',UI),false]);
  for(const job of UI) assert.ok(whole.needs(job).includes('llmlint-published'),job);
  for(const job of [...LLMLINT,'verify-crate','verify-pypi','verify-npm','verify-sdk-npm','verify-sdk-pypi']) assert.ok(whole.needs('llmlint-published').includes(job),job);
  for(const job of [...LLMLINT,'upload','darwin','upload-darwin']) assert.ok(!whole.needs(job).some(need=>/(^|-)ui(-|$)/.test(need)),`${job} waits for the UI`);
  for(const lost of UI) {
    const ran=released(lost,{},[lost]);
    assert.deepEqual([ran.of(LLMLINT),ran.failed],[all('success',LLMLINT),true],lost);
    assert.deepEqual(ran.of(UI),UI.map(job=>job===lost?'failure':'success'),lost);
  }
  for(const [lost,left] of [['build-ui',all('skipped',UI)],['build-ui-wheels',['success','success','skipped']]]) {
    const ran=released(lost,{},[lost]);
    assert.deepEqual([ran.of(LLMLINT),ran.of(UI),ran.failed],[all('success',LLMLINT),left,true],lost);
  }
});
test('the UI waits where anything of llmlint\'s failed, and holds to what is switched on',()=>{
  for(const lost of [...LLMLINT,'verify-crate','verify-npm','verify-sdk-npm','build-sdks','darwin','verdict']) assert.deepEqual(released(`after-${lost}`,{},[lost]).of(UI),all('skipped',UI),lost);
  assert.deepEqual(released('no-npm',{publishNpm:false,npmPublished:false}).of(UI),['skipped','success','success']);
  assert.deepEqual(released('no-crates',{publishCrate:false}).of(UI),['success','skipped','success']);
  const quiet=released('no-pypi',{publishSdkPypi:false});
  assert.deepEqual([quiet.of(UI),quiet.failed],[['success','success','skipped'],false],'without PYPI_TOKEN the wheel is skipped, and nothing fails for it');
});
