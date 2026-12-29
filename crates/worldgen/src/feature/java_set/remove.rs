//! `HashMap.removeNode`, whose tree rebalancing decides the order of what is left in a bucket.

use super::{NIL, PosSet, spread};

impl PosSet {
    pub fn remove(&mut self, pos: [i32; 3]) -> bool {
        let node = self.find(pos, spread(pos));
        if node == NIL {
            return false;
        }
        if self.nodes[node as usize].tree { self.remove_tree_node(node) } else { self.unlink(node) }
        self.size -= 1;
        true
    }

    fn unlink(&mut self, node: u32) {
        let entry = self.nodes[node as usize];
        let bucket = self.bucket(entry.hash);
        if self.table[bucket] == node {
            self.table[bucket] = entry.next;
        } else {
            let mut before = self.table[bucket];
            while self.nodes[before as usize].next != node {
                before = self.nodes[before as usize].next;
            }
            self.nodes[before as usize].next = entry.next;
        }
        if entry.next != NIL {
            self.nodes[entry.next as usize].prev = entry.prev;
        }
    }

    /// Puts `child` where `node` hangs, on a parent there is.
    fn replace_child(&mut self, parent: u32, node: u32, child: u32) {
        let parent = &mut self.nodes[parent as usize];
        if parent.left == node {
            parent.left = child;
        } else if parent.right == node {
            parent.right = child;
        }
    }

    fn set_parent(&mut self, node: u32, parent: u32) {
        if node != NIL {
            self.nodes[node as usize].parent = parent;
        }
    }

    fn remove_tree_node(&mut self, node: u32) {
        let bucket = self.bucket(self.nodes[node as usize].hash);
        let mut root = self.root(self.table[bucket]);
        self.unlink(node);
        let first = self.table[bucket];
        if first == NIL {
            return;
        }
        let left = self.left_of(root);
        if self.right_of(root) == NIL || left == NIL || self.left_of(left) == NIL {
            self.untreeify(first);
            return;
        }
        if self.left_of(node) != NIL && self.right_of(node) != NIL {
            root = self.swap_with_successor(node, root);
        }
        let below = if self.left_of(node) != NIL { self.left_of(node) } else { self.right_of(node) };
        let replacement = if below != NIL { below } else { node };
        if replacement != node {
            let parent = self.parent_of(node);
            self.set_parent(replacement, parent);
            if parent == NIL {
                root = replacement;
                self.paint(root, false);
            } else {
                self.replace_child(parent, node, replacement);
            }
            let entry = &mut self.nodes[node as usize];
            (entry.left, entry.right, entry.parent) = (NIL, NIL, NIL);
        }
        if !self.is_red(node) {
            root = self.balance_deletion(root, replacement);
        }
        if replacement == node {
            let parent = self.parent_of(node);
            self.set_parent(node, NIL);
            if parent != NIL {
                self.replace_child(parent, node, NIL);
            }
        }
        self.move_root_to_front(bucket, root);
    }

    /// Trades places with the next node up, which has no left child, and returns the root.
    fn swap_with_successor(&mut self, node: u32, root: u32) -> u32 {
        let (left, right, parent) = (self.left_of(node), self.right_of(node), self.parent_of(node));
        let mut next = right;
        while self.left_of(next) != NIL {
            next = self.left_of(next);
        }
        let (next_red, red) = (self.is_red(next), self.is_red(node));
        self.paint(next, red);
        self.paint(node, next_red);
        let next_right = self.right_of(next);
        if next == right {
            self.set_parent(node, next);
            self.nodes[next as usize].right = node;
        } else {
            let next_parent = self.parent_of(next);
            self.set_parent(node, next_parent);
            self.replace_child(next_parent, next, node);
            self.nodes[next as usize].right = right;
            self.set_parent(right, next);
        }
        self.nodes[node as usize].left = NIL;
        self.nodes[node as usize].right = next_right;
        self.set_parent(next_right, node);
        self.nodes[next as usize].left = left;
        self.set_parent(left, next);
        self.set_parent(next, parent);
        if parent == NIL {
            return next;
        }
        self.replace_child(parent, node, next);
        root
    }

    fn balance_deletion(&mut self, mut root: u32, mut x: u32) -> u32 {
        loop {
            if x == NIL || x == root {
                return root;
            }
            let mut parent = self.parent_of(x);
            if parent == NIL {
                self.paint(x, false);
                return x;
            }
            if self.is_red(x) {
                self.paint(x, false);
                return root;
            }
            let on_left = self.left_of(parent) == x;
            let mut sibling = self.child(parent, !on_left);
            if self.is_red(sibling) {
                self.paint(sibling, false);
                self.paint(parent, true);
                root = self.rotate(root, parent, on_left);
                parent = self.parent_of(x);
                sibling = self.child(parent, !on_left);
            }
            if sibling == NIL {
                x = parent;
                continue;
            }
            let (near, far) = (self.child(sibling, on_left), self.child(sibling, !on_left));
            if !self.is_red(near) && !self.is_red(far) {
                self.paint(sibling, true);
                x = parent;
                continue;
            }
            if !self.is_red(far) {
                self.paint(near, false);
                self.paint(sibling, true);
                root = self.rotate(root, sibling, !on_left);
                parent = self.parent_of(x);
                sibling = self.child(parent, !on_left);
            }
            if sibling != NIL {
                let red = self.is_red(parent);
                self.paint(sibling, red);
                self.paint(self.child(sibling, !on_left), false);
            }
            if parent != NIL {
                self.paint(parent, false);
                root = self.rotate(root, parent, on_left);
            }
            x = root;
        }
    }

    fn child(&self, node: u32, left: bool) -> u32 {
        if left { self.left_of(node) } else { self.right_of(node) }
    }

    fn rotate(&mut self, root: u32, node: u32, left: bool) -> u32 {
        if left { self.rotate_left(root, node) } else { self.rotate_right(root, node) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every bucket's tree must stay a red-black tree over exactly the nodes its chain links.
    fn check(set: &PosSet) {
        fn black_height(set: &PosSet, node: u32) -> usize {
            if node == NIL {
                return 1;
            }
            let (left, right) = (set.left_of(node), set.right_of(node));
            for child in [left, right] {
                assert!(child == NIL || set.parent_of(child) == node);
                assert!(!(set.is_red(node) && set.is_red(child)));
            }
            let height = black_height(set, left);
            assert_eq!(height, black_height(set, right));
            height + usize::from(!set.is_red(node))
        }
        for &first in set.table.iter().filter(|&&first| first != NIL && set.nodes[first as usize].tree) {
            assert_eq!(set.root(first), first);
            black_height(set, first);
        }
    }

    #[test]
    fn removing_keeps_the_rest() {
        // Positions 4096 apart in x share a bucket until the table outgrows them.
        let positions: Vec<[i32; 3]> = (0..600).map(|n| [(n % 60) * 4096, 0, 961 * (n / 60)]).collect();
        let mut set = PosSet::default();
        for &position in &positions {
            assert!(set.insert(position));
        }
        let mut left = positions.clone();
        let mut at = 7;
        while !left.is_empty() {
            at = (at * 31 + 11) % left.len();
            let gone = left.swap_remove(at);
            assert!(set.remove(gone));
            assert!(!set.contains(gone) && !set.remove(gone));
            check(&set);
            let mut listed = set.to_vec();
            listed.sort_unstable();
            let mut expected = left.clone();
            expected.sort_unstable();
            assert_eq!(listed, expected);
        }
        assert!(set.is_empty());
    }
}
