import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { workflows, root } from '../workflow-graph.mjs';
const jobs=workflows()['ci.yml'].jobs;
const run = (needs,id) => {
  const step=jobs[id].steps.find(s=>s.run);
  assert.equal(step.env.NEEDS_JSON,'${{ toJSON(needs) }}');
  return spawnSync('bash',['-euo','pipefail','-c',step.run],{cwd:root,encoding:'utf8',env:{...process.env,NEEDS_JSON:JSON.stringify(needs)}});
};
const routed={gate:'true',portable:'true',install:'true',packaging:'true',live:'true'};
const policy=(outputs)=>({result:'success',outputs:{macosRequired:'true',reason:'ordinary PR',...routed,...outputs}});
for(const [id,lane] of [['cross-macos','portable'],['install-macos','install']]) test(`${id} drives its production step across success, failure, cancellation, omission and routing`,()=>{
  const needs = {policy:policy({}),gate:{result:'success'},macos:{result:'success'}};
  assert.equal(run(needs,id).status,0);
  for(const result of ['failure','cancelled','skipped',undefined]) {
    assert.notEqual(run({...needs,macos:{result}},id).status,0);
    assert.notEqual(run({...needs,gate:{result}},id).status,0);
    assert.notEqual(run({...needs,policy:{...needs.policy,result}},id).status,0);
  }
  const omitted = {...needs,policy:policy({macosRequired:'false',reason:'verified release-only diff'}),macos:{result:'skipped'}};
  const output = run(omitted,id); assert.equal(output.status,0);assert.match(output.stdout,/intentionally omitted/);assert.doesNotMatch(output.stdout,/assertions succeeded/);
  assert.notEqual(run({...omitted,macos:{result:'success'}},id).status,0);
  assert.notEqual(run({...omitted,policy:{result:'success',outputs:{}}},id).status,0);
  // The route skipped the gate and the whole lane: both skips are predicted, so the carrier passes.
  const none={policy:policy({gate:'false',portable:'false',install:'false',packaging:'false',live:'false'}),gate:{result:'skipped'},macos:{result:'skipped'}};
  const quiet=run(none,id);assert.equal(quiet.status,0,quiet.stderr);assert.match(quiet.stdout,/not routed/);
  assert.notEqual(run({...none,gate:{result:'success'}},id).status,0,'a gate the route skipped cannot have run');
  assert.notEqual(run({...none,macos:{result:'success'}},id).status,0,'a lane the route skipped cannot have run');
  assert.notEqual(run({...needs,gate:{result:'skipped'}},id).status,0,'a routed gate cannot pass by skipping');
  // The lane ran for another project only: this carrier says its own proof was not routed.
  const other=run({...needs,policy:policy({[lane]:'false'})},id);assert.equal(other.status,0);assert.match(other.stdout,/not routed/);
  assert.notEqual(run({...needs,policy:policy({[lane]:'false'}),macos:{result:'failure'}},id).status,0,'a failed lane fails both carriers');
});
