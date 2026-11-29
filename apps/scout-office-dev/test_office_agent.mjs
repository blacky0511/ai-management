import assert from 'node:assert/strict';
import test from 'node:test';
import { Socket } from 'node:net';
import { run } from './office_agent.mjs';

test('the installed office harness accepts owner input and returns only the final JSON text', async t => {
  const previous = process.env.DSH_INFERHUB_API_KEY;
  process.env.DSH_INFERHUB_API_KEY = 'offline-test';
  t.after(() => {
    if (previous === undefined) delete process.env.DSH_INFERHUB_API_KEY;
    else process.env.DSH_INFERHUB_API_KEY = previous;
  });
  t.mock.method(Socket.prototype,'connect',() => assert.fail('offline adapter must not open sockets'));
  const payload = {text: '  그대로\n"유지"  ',message_id:201,reply_to_message_id:101};
  const fetch = t.mock.method(globalThis,'fetch',async (url, options) => {
    assert.equal(String(url),'https://api.inferhub.dev/v1/chat/completions');
    const body = JSON.parse(options.body);
    assert.deepEqual(body.tools ?? [], []);
    assert.ok(JSON.stringify(body.messages).includes('reply_to_message_id'));
    const chunk = (delta,finish_reason) => JSON.stringify({
      id:'fixture',object:'chat.completion.chunk',created:1,model:'combo/ds1017',
      choices:[{index:0,delta,finish_reason}],
    });
    return new Response(['data: '+chunk({role:'assistant',content:'{"answer":"확인"}'},null),
      'data: '+chunk({},'stop'),'data: [DONE]',''].join('\n\n'),
      {headers:{'Content-Type':'text/event-stream'}});
  });
  assert.deepEqual(await run('elvin-chat',payload),{answer:'확인'});
  assert.equal(fetch.mock.callCount(),1);
  let started = false;
  await run('jean',payload,() => {
    assert.equal(fetch.mock.callCount(),1);
    started = true;
  });
  assert.ok(started);
  assert.equal(fetch.mock.callCount(),2);
});

test('web chat uses the selected Astra Responses model and owner instructions without tools', async t => {
  const previous = process.env.DSH_INFERHUB_API_KEY;
  process.env.DSH_INFERHUB_API_KEY = 'offline-test';
  t.after(() => {
    if (previous === undefined) delete process.env.DSH_INFERHUB_API_KEY;
    else process.env.DSH_INFERHUB_API_KEY = previous;
  });
  t.mock.method(Socket.prototype, 'connect', () => assert.fail('offline fixture must not open sockets'));
  const fetch = t.mock.method(globalThis, 'fetch', async (url, options) => {
    assert.equal(String(url), 'https://api.inferhub.dev/v1/responses');
    const request = JSON.parse(options.body);
    assert.equal(request.model, 'gpt-6.2-astra');
    assert.deepEqual(request.tools ?? [], []);
    assert.ok(JSON.stringify(request).includes('담당자 설정 시험'));
    assert.ok(JSON.stringify(request).includes('내 웹 대화만 사용'));
    const text = '{"answer":"웹 답변"}';
    const item = {id:'msg_1', type:'message', role:'assistant', status:'completed',
                  content:[{type:'output_text', text, annotations:[]}]};
    const events = [
      {type:'response.output_item.added', output_index:0, item:{...item, content:[]}},
      {type:'response.output_text.delta', output_index:0, content_index:0, delta:text},
      {type:'response.output_item.done', output_index:0, item},
      {type:'response.completed', response:{id:'resp_1', status:'completed', model:request.model, output:[item]}},
    ];
    return new Response(events.map(e => 'event: '+e.type+'\ndata: '+JSON.stringify(e)+'\n\n').join(''),
                        {headers:{'Content-Type':'text/event-stream'}});
  });
  const settings = {model:'gpt-6.2-astra', instructions:'담당자 설정 시험'};
  const result = await run('elvin-web-chat', {text:'내 웹 대화만 사용',history:[]}, undefined, settings);
  assert.deepEqual(result, {answer:'웹 답변'});
  assert.equal(fetch.mock.callCount(), 1);
});
