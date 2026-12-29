use super::{NIL, PosSet};

fn tie_break(a: [i32; 3], b: [i32; 3]) -> i32 {
    if (a[1], a[2], a[0]) <= (b[1], b[2], b[0]) { -1 } else { 1 }
}

impl PosSet {
    fn hash_of(&self, node: u32) -> i32 {
        self.nodes[node as usize].hash
    }

    pub(super) fn left_of(&self, node: u32) -> u32 {
        if node == NIL { NIL } else { self.nodes[node as usize].left }
    }

    pub(super) fn right_of(&self, node: u32) -> u32 {
        if node == NIL { NIL } else { self.nodes[node as usize].right }
    }

    pub(super) fn parent_of(&self, node: u32) -> u32 {
        if node == NIL { NIL } else { self.nodes[node as usize].parent }
    }

    pub(super) fn is_red(&self, node: u32) -> bool {
        node != NIL && self.nodes[node as usize].red
    }

    pub(super) fn paint(&mut self, node: u32, red: bool) {
        if node != NIL {
            self.nodes[node as usize].red = red;
        }
    }

    pub(super) fn root(&self, mut node: u32) -> u32 {
        while self.nodes[node as usize].parent != NIL {
            node = self.nodes[node as usize].parent;
        }
        node
    }

    pub(super) fn find_tree(&self, mut node: u32, hash: i32, pos: [i32; 3]) -> u32 {
        while node != NIL {
            let entry = &self.nodes[node as usize];
            if entry.hash > hash {
                node = entry.left;
            } else if entry.hash < hash {
                node = entry.right;
            } else if entry.pos == pos {
                return node;
            } else if entry.left == NIL {
                node = entry.right;
            } else if entry.right == NIL {
                node = entry.left;
            } else {
                let found = self.find_tree(entry.right, hash, pos);
                if found != NIL {
                    return found;
                }
                node = entry.left;
            }
        }
        NIL
    }

    pub(super) fn move_root_to_front(&mut self, bucket: usize, root: u32) {
        let first = self.table[bucket];
        if root == first {
            return;
        }
        self.table[bucket] = root;
        let (prev, next) = (self.nodes[root as usize].prev, self.nodes[root as usize].next);
        if next != NIL {
            self.nodes[next as usize].prev = prev;
        }
        if prev != NIL {
            self.nodes[prev as usize].next = next;
        }
        if first != NIL {
            self.nodes[first as usize].prev = root;
        }
        self.nodes[root as usize].next = first;
        self.nodes[root as usize].prev = NIL;
    }

    fn attach(&mut self, parent: u32, child: u32, left: bool) {
        self.nodes[child as usize].parent = parent;
        if left {
            self.nodes[parent as usize].left = child;
        } else {
            self.nodes[parent as usize].right = child;
        }
    }

    pub(super) fn treeify(&mut self, bucket: usize) {
        let mut root = NIL;
        let mut node = self.table[bucket];
        while node != NIL {
            let next = self.nodes[node as usize].next;
            self.nodes[node as usize].left = NIL;
            self.nodes[node as usize].right = NIL;
            if root == NIL {
                self.nodes[node as usize].parent = NIL;
                self.nodes[node as usize].red = false;
                root = node;
            } else {
                let (hash, pos) = (self.nodes[node as usize].hash, self.nodes[node as usize].pos);
                let mut at = root;
                loop {
                    let dir = self.direction(at, hash, pos);
                    let child = if dir <= 0 { self.nodes[at as usize].left } else { self.nodes[at as usize].right };
                    if child == NIL {
                        self.attach(at, node, dir <= 0);
                        root = self.balance_insertion(root, node);
                        break;
                    }
                    at = child;
                }
            }
            node = next;
        }
        self.move_root_to_front(bucket, root);
    }

    fn direction(&self, at: u32, hash: i32, pos: [i32; 3]) -> i32 {
        let other = self.hash_of(at);
        if other > hash {
            -1
        } else if other < hash {
            1
        } else {
            tie_break(pos, self.nodes[at as usize].pos)
        }
    }

    pub(super) fn put_tree(&mut self, bucket: usize, hash: i32, pos: [i32; 3]) -> bool {
        let root = self.root(self.table[bucket]);
        let mut searched = false;
        let mut at = root;
        loop {
            let entry = self.nodes[at as usize];
            let dir = if entry.hash > hash {
                -1
            } else if entry.hash < hash {
                1
            } else if entry.pos == pos {
                return false;
            } else {
                if !searched {
                    searched = true;
                    let found_left = entry.left != NIL && self.find_tree(entry.left, hash, pos) != NIL;
                    if found_left || entry.right != NIL && self.find_tree(entry.right, hash, pos) != NIL {
                        return false;
                    }
                }
                tie_break(pos, entry.pos)
            };
            let child = if dir <= 0 { entry.left } else { entry.right };
            if child == NIL {
                let node = self.allocate(pos, hash, true);
                self.attach(at, node, dir <= 0);
                self.nodes[at as usize].next = node;
                self.nodes[node as usize].prev = at;
                self.nodes[node as usize].next = entry.next;
                if entry.next != NIL {
                    self.nodes[entry.next as usize].prev = node;
                }
                let root = self.balance_insertion(root, node);
                self.move_root_to_front(bucket, root);
                return true;
            }
            at = child;
        }
    }

    pub(super) fn rotate_left(&mut self, mut root: u32, node: u32) -> u32 {
        let right = self.right_of(node);
        if node == NIL || right == NIL {
            return root;
        }
        let inner = self.nodes[right as usize].left;
        self.nodes[node as usize].right = inner;
        if inner != NIL {
            self.nodes[inner as usize].parent = node;
        }
        let parent = self.nodes[node as usize].parent;
        self.nodes[right as usize].parent = parent;
        if parent == NIL {
            root = right;
            self.nodes[right as usize].red = false;
        } else if self.nodes[parent as usize].left == node {
            self.nodes[parent as usize].left = right;
        } else {
            self.nodes[parent as usize].right = right;
        }
        self.nodes[right as usize].left = node;
        self.nodes[node as usize].parent = right;
        root
    }

    pub(super) fn rotate_right(&mut self, mut root: u32, node: u32) -> u32 {
        let left = self.left_of(node);
        if node == NIL || left == NIL {
            return root;
        }
        let inner = self.nodes[left as usize].right;
        self.nodes[node as usize].left = inner;
        if inner != NIL {
            self.nodes[inner as usize].parent = node;
        }
        let parent = self.nodes[node as usize].parent;
        self.nodes[left as usize].parent = parent;
        if parent == NIL {
            root = left;
            self.nodes[left as usize].red = false;
        } else if self.nodes[parent as usize].right == node {
            self.nodes[parent as usize].right = left;
        } else {
            self.nodes[parent as usize].left = left;
        }
        self.nodes[left as usize].right = node;
        self.nodes[node as usize].parent = left;
        root
    }

    fn balance_insertion(&mut self, mut root: u32, mut x: u32) -> u32 {
        self.nodes[x as usize].red = true;
        loop {
            let mut xp = self.parent_of(x);
            if xp == NIL {
                self.nodes[x as usize].red = false;
                return x;
            }
            let mut xpp = self.parent_of(xp);
            if !self.is_red(xp) || xpp == NIL {
                return root;
            }
            let xppl = self.left_of(xpp);
            let left_side = xp == xppl;
            let uncle = if left_side { self.right_of(xpp) } else { xppl };
            if self.is_red(uncle) {
                self.paint(uncle, false);
                self.paint(xp, false);
                self.paint(xpp, true);
                x = xpp;
                continue;
            }
            let inner = if left_side { self.right_of(xp) } else { self.left_of(xp) };
            if x == inner {
                x = xp;
                root = if left_side { self.rotate_left(root, x) } else { self.rotate_right(root, x) };
                xp = self.parent_of(x);
                xpp = self.parent_of(xp);
            }
            if xp != NIL {
                self.paint(xp, false);
                if xpp != NIL {
                    self.paint(xpp, true);
                    root = if left_side { self.rotate_right(root, xpp) } else { self.rotate_left(root, xpp) };
                }
            }
        }
    }
}
