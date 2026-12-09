package main

import (
	"fmt"
	"math/rand/v2"
)

func main() {
	sum := 0
	for i := 0; i < 10000000; i++ {
		sum = sum + rand.IntN(10) + 1
	}
	fmt.Print(sum)
}
