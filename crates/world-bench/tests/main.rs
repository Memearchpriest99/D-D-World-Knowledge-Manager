//! Every suite in one binary: it links once, and all the tests share one pool of threads (and each built World).
mod assistant;
mod building;
mod check;
mod cli;
mod common;
mod conversation;
mod harness;
mod knowers;
mod reference;
mod report;
mod requests;
mod run;
mod runs;
mod scoring;
mod search;
mod secret_nodes;
mod wording;
