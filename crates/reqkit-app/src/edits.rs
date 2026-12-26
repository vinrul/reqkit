use crate::engine::Draft;
use rustman_core::domain::request::{BodyType, HttpMethod};
use std::collections::VecDeque;

// Keep edits in memory only. Never restore request identity, auth, attachments,
// script approval, the active connection, or a previous HTTP response.
#[derive(PartialEq)]
pub struct Edit {
    method: HttpMethod,
    kind: BodyType,
    url: String,
    headers: String,
    params: String,
    body: String,
    graphql: String,
    pre: String,
    test: String,
    vars: String,
    message: String,
}
impl Edit {
    pub fn capture(d: &Draft) -> Self {
        let r = &d.req;
        Self {
            method: r.method.clone(),
            kind: r.body_type.clone(),
            url: r.url.clone(),
            headers: d.headers.clone(),
            params: d.params.clone(),
            body: r.body.clone(),
            graphql: r.graphql_variables.clone(),
            pre: r.pre_request_script.clone(),
            test: r.test_script.clone(),
            vars: d.vars.clone(),
            message: d.socket.input.clone(),
        }
    }
    fn unchanged(&self, d: &Draft) -> bool {
        let r = &d.req;
        self.method == r.method
            && self.kind == r.body_type
            && self.url == r.url
            && self.headers == d.headers
            && self.params == d.params
            && self.body == r.body
            && self.graphql == r.graphql_variables
            && self.pre == r.pre_request_script
            && self.test == r.test_script
            && self.vars == d.vars
            && self.message == d.socket.input
    }
    fn cost(&self) -> usize {
        self.url.len()
            + self.headers.len()
            + self.params.len()
            + self.body.len()
            + self.graphql.len()
            + self.pre.len()
            + self.test.len()
            + self.vars.len()
            + self.message.len()
    }
    fn apply(self, d: &mut Draft) {
        d.req.method = self.method;
        d.req.body_type = self.kind;
        d.req.url = self.url;
        d.headers = self.headers;
        d.params = self.params;
        d.req.body = self.body;
        d.req.graphql_variables = self.graphql;
        d.req.pre_request_script = self.pre;
        d.req.test_script = self.test;
        d.vars = self.vars;
        d.socket.input = self.message;
    }
}
#[derive(Default)]
pub struct Edits {
    past: VecDeque<Edit>,
    future: VecDeque<Edit>,
}
fn push(queue: &mut VecDeque<Edit>, edit: Edit) {
    queue.push_back(edit);
    while queue.len() > 30 || queue.iter().map(Edit::cost).sum::<usize>() > 4 * 1024 * 1024 {
        queue.pop_front();
    }
}
impl Draft {
    pub fn remember_change(&mut self, before: Edit) {
        if !before.unchanged(self) {
            self.edits.future.clear();
            push(&mut self.edits.past, before);
        }
    }
    pub fn can_step(&self, redo: bool) -> bool {
        !self.socket.active()
            && self.pending.is_none()
            && if redo {
                !self.edits.future.is_empty()
            } else {
                !self.edits.past.is_empty()
            }
    }
    pub fn step(&mut self, redo: bool) {
        if !self.can_step(redo) {
            return;
        }
        let current = Edit::capture(self);
        let (from, to) = if redo {
            (&mut self.edits.future, &mut self.edits.past)
        } else {
            (&mut self.edits.past, &mut self.edits.future)
        };
        if let Some(edit) = from.pop_back() {
            push(to, current);
            edit.apply(self)
        }
    }
}
