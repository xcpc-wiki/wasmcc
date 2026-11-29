import type { Language } from './types.ts';

interface Example {
  source: string;
  input: string;
}

export const examples: Record<Language, Example> = {
  c: {
    input: '5\n1 2 3 4 5',
    source: `#include <stdio.h>

int main() {
  int n;
  scanf("%d", &n);

  int sum = 0;
  for (int i = 0; i < n; i++) {
    int number;
    scanf("%d", &number);
    sum += number;
  }

  printf("sum = %d\\n", sum);
  return 0;
}
`,
  },
  cpp: {
    input: '5\n8 3 5 1 9',
    source: `#include <bits/stdc++.h>
using namespace std;

int main() {
  int n;
  cin >> n;
  vector<int> a(n);
  for (auto &x : a) cin >> x;
  sort(a.begin(), a.end());
  for (auto x : a) cout << x << ' ';
  cout << '\\n';
  return 0;
}
`,
  },
};
