#include <cuda_runtime.h>
#include <openssl/sha.h>

#include <algorithm>
#include <array>
#include <chrono>
#include <cstdint>
#include <cstdlib>
#include <iomanip>
#include <iostream>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>

__device__ __constant__ uint32_t SHA256_K[64] = {
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2
};

__device__ __forceinline__ uint32_t rotateRight(uint32_t value, uint32_t bits) {
    return (value >> bits) | (value << (32 - bits));
}

__device__ __forceinline__ void hashNonce(const uint32_t* preHash, uint64_t nonce, uint32_t* digest) {
    uint32_t words[64];
#pragma unroll
    for (int index = 0; index < 8; ++index) words[index] = preHash[index];
    words[8] = __byte_perm(static_cast<uint32_t>(nonce), 0, 0x0123);
    words[9] = __byte_perm(static_cast<uint32_t>(nonce >> 32), 0, 0x0123);
    words[10] = 0x80000000;
#pragma unroll
    for (int index = 11; index < 15; ++index) words[index] = 0;
    words[15] = 320;
#pragma unroll
    for (int index = 16; index < 64; ++index) {
        const uint32_t x = words[index - 15];
        const uint32_t y = words[index - 2];
        const uint32_t s0 = rotateRight(x, 7) ^ rotateRight(x, 18) ^ (x >> 3);
        const uint32_t s1 = rotateRight(y, 17) ^ rotateRight(y, 19) ^ (y >> 10);
        words[index] = words[index - 16] + s0 + words[index - 7] + s1;
    }
    uint32_t a = 0x6a09e667;
    uint32_t b = 0xbb67ae85;
    uint32_t c = 0x3c6ef372;
    uint32_t d = 0xa54ff53a;
    uint32_t e = 0x510e527f;
    uint32_t f = 0x9b05688c;
    uint32_t g = 0x1f83d9ab;
    uint32_t h = 0x5be0cd19;
#pragma unroll
    for (int index = 0; index < 64; ++index) {
        const uint32_t s1 = rotateRight(e, 6) ^ rotateRight(e, 11) ^ rotateRight(e, 25);
        const uint32_t choice = (e & f) ^ (~e & g);
        const uint32_t first = h + s1 + choice + SHA256_K[index] + words[index];
        const uint32_t s0 = rotateRight(a, 2) ^ rotateRight(a, 13) ^ rotateRight(a, 22);
        const uint32_t majority = (a & b) ^ (a & c) ^ (b & c);
        const uint32_t second = s0 + majority;
        h = g;
        g = f;
        f = e;
        e = d + first;
        d = c;
        c = b;
        b = a;
        a = first + second;
    }
    digest[0] = a + 0x6a09e667;
    digest[1] = b + 0xbb67ae85;
    digest[2] = c + 0x3c6ef372;
    digest[3] = d + 0xa54ff53a;
    digest[4] = e + 0x510e527f;
    digest[5] = f + 0x9b05688c;
    digest[6] = g + 0x1f83d9ab;
    digest[7] = h + 0x5be0cd19;
}

__device__ __forceinline__ bool meetsTarget(const uint32_t* digest, const uint32_t* target) {
#pragma unroll
    for (int index = 0; index < 8; ++index) {
        if (digest[index] < target[index]) return true;
        if (digest[index] > target[index]) return false;
    }
    return true;
}

__global__ void validateKernel(const uint32_t* preHash, const uint64_t* nonces, uint32_t* digests, int count) {
    const int index = blockIdx.x * blockDim.x + threadIdx.x;
    if (index < count) hashNonce(preHash, nonces[index], digests + index * 8);
}

__global__ void mineKernel(const uint32_t* preHash, const uint32_t* target, uint64_t base,
                           uint32_t iterations, unsigned long long* result) {
    const uint64_t thread = static_cast<uint64_t>(blockIdx.x) * blockDim.x + threadIdx.x;
    const uint64_t first = base + thread * iterations;
    for (uint32_t iteration = 0; iteration < iterations; ++iteration) {
        if (*result != ~0ULL) return;
        const uint64_t nonce = first + iteration;
        uint32_t digest[8];
        hashNonce(preHash, nonce, digest);
        if (meetsTarget(digest, target)) atomicMin(result, static_cast<unsigned long long>(nonce));
    }
}

void check(cudaError_t status, const char* operation) {
    if (status != cudaSuccess) throw std::runtime_error(std::string(operation) + ": " + cudaGetErrorString(status));
}

std::vector<uint8_t> parseHex(const std::string& value, size_t bytes) {
    const std::string hex = value.rfind("0x", 0) == 0 ? value.substr(2) : value;
    if (hex.size() != bytes * 2 || hex.find_first_not_of("0123456789abcdefABCDEF") != std::string::npos) {
        throw std::runtime_error("Expected 0x-prefixed hex with exactly " + std::to_string(bytes) + " bytes");
    }
    std::vector<uint8_t> output(bytes);
    for (size_t index = 0; index < bytes; ++index) output[index] = std::stoul(hex.substr(index * 2, 2), nullptr, 16);
    return output;
}

std::vector<uint32_t> bigEndianWords(const std::vector<uint8_t>& bytes) {
    std::vector<uint32_t> words(bytes.size() / 4);
    for (size_t index = 0; index < words.size(); ++index) {
        words[index] = (static_cast<uint32_t>(bytes[index * 4]) << 24) |
                       (static_cast<uint32_t>(bytes[index * 4 + 1]) << 16) |
                       (static_cast<uint32_t>(bytes[index * 4 + 2]) << 8) |
                       static_cast<uint32_t>(bytes[index * 4 + 3]);
    }
    return words;
}

std::array<uint8_t, 32> referenceHash(const std::vector<uint8_t>& preHash, uint64_t nonce) {
    uint8_t payload[40];
    std::copy(preHash.begin(), preHash.end(), payload);
    for (int index = 0; index < 8; ++index) payload[32 + index] = static_cast<uint8_t>(nonce >> (index * 8));
    std::array<uint8_t, 32> digest{};
    SHA256(payload, sizeof(payload), digest.data());
    return digest;
}

std::string sealHex(uint64_t nonce) {
    std::ostringstream output;
    output << "0x" << std::hex << std::setfill('0');
    for (int index = 0; index < 8; ++index) output << std::setw(2) << static_cast<unsigned>((nonce >> (index * 8)) & 0xff);
    return output.str();
}

uint64_t positiveInteger(const char* value, const char* option) {
    const uint64_t parsed = std::strtoull(value, nullptr, 10);
    if (!parsed) throw std::runtime_error(std::string(option) + " must be a positive integer");
    return parsed;
}

int main(int argc, char** argv) {
    try {
        uint64_t seconds = 30;
        uint32_t blocks = 2048;
        uint32_t threads = 256;
        uint32_t iterations = 4096;
        std::string preHashHex = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
        std::string targetHex;
        bool validateOnly = false;
        for (int index = 1; index < argc; ++index) {
            const std::string option = argv[index];
            if (option == "--help") {
                std::cout << "Usage: mfcoin-cuda-miner [--seconds N] [--blocks N] [--threads N] [--iterations N]"
                             " [--pre-hash HEX32] [--target HEX32] [--validate-only]\n";
                return 0;
            }
            if (option == "--validate-only") {
                validateOnly = true;
                continue;
            }
            if (index + 1 >= argc) throw std::runtime_error("Missing value for " + option);
            const char* value = argv[++index];
            if (option == "--seconds") seconds = positiveInteger(value, "--seconds");
            else if (option == "--blocks") blocks = positiveInteger(value, "--blocks");
            else if (option == "--threads") threads = positiveInteger(value, "--threads");
            else if (option == "--iterations") iterations = positiveInteger(value, "--iterations");
            else if (option == "--pre-hash") preHashHex = value;
            else if (option == "--target") targetHex = value;
            else throw std::runtime_error("Unknown option: " + option);
        }
        if (threads > 1024) throw std::runtime_error("--threads cannot exceed 1024");
        const auto preHashBytes = parseHex(preHashHex, 32);
        const auto preHash = bigEndianWords(preHashBytes);
        const auto targetBytes = targetHex.empty() ? std::vector<uint8_t>(32, 0) : parseHex(targetHex, 32);
        const auto target = bigEndianWords(targetBytes);
        const std::vector<uint64_t> testNonces = {0, 1, 32, 255, 256, 0xffffffffULL, 0x100000000ULL, 0x123456789abcdefULL};

        uint32_t* devicePreHash = nullptr;
        uint32_t* deviceTarget = nullptr;
        uint64_t* deviceNonces = nullptr;
        uint32_t* deviceDigests = nullptr;
        unsigned long long* deviceResult = nullptr;
        check(cudaMalloc(&devicePreHash, preHash.size() * sizeof(uint32_t)), "cudaMalloc preHash");
        check(cudaMalloc(&deviceTarget, target.size() * sizeof(uint32_t)), "cudaMalloc target");
        check(cudaMalloc(&deviceNonces, testNonces.size() * sizeof(uint64_t)), "cudaMalloc nonces");
        check(cudaMalloc(&deviceDigests, testNonces.size() * 8 * sizeof(uint32_t)), "cudaMalloc digests");
        check(cudaMalloc(&deviceResult, sizeof(unsigned long long)), "cudaMalloc result");
        check(cudaMemcpy(devicePreHash, preHash.data(), preHash.size() * sizeof(uint32_t), cudaMemcpyHostToDevice), "copy preHash");
        check(cudaMemcpy(deviceTarget, target.data(), target.size() * sizeof(uint32_t), cudaMemcpyHostToDevice), "copy target");
        check(cudaMemcpy(deviceNonces, testNonces.data(), testNonces.size() * sizeof(uint64_t), cudaMemcpyHostToDevice), "copy nonces");
        validateKernel<<<1, static_cast<uint32_t>(testNonces.size())>>>(devicePreHash, deviceNonces, deviceDigests, testNonces.size());
        check(cudaGetLastError(), "validateKernel launch");
        std::vector<uint32_t> gpuDigests(testNonces.size() * 8);
        check(cudaMemcpy(gpuDigests.data(), deviceDigests, gpuDigests.size() * sizeof(uint32_t), cudaMemcpyDeviceToHost), "copy validation digests");
        for (size_t test = 0; test < testNonces.size(); ++test) {
            const auto expected = referenceHash(preHashBytes, testNonces[test]);
            for (size_t word = 0; word < 8; ++word) {
                const uint32_t actual = gpuDigests[test * 8 + word];
                for (size_t byte = 0; byte < 4; ++byte) {
                    if (expected[word * 4 + byte] != static_cast<uint8_t>(actual >> (24 - byte * 8))) {
                        throw std::runtime_error("GPU self-test mismatch at nonce " + std::to_string(testNonces[test]));
                    }
                }
            }
        }
        cudaFree(deviceNonces);
        cudaFree(deviceDigests);
        std::cout << "self-test: " << testNonces.size() << "/" << testNonces.size() << " GPU hashes match OpenSSL\n";
        if (validateOnly) return 0;

        cudaDeviceProp properties{};
        int device = 0;
        check(cudaGetDevice(&device), "cudaGetDevice");
        check(cudaGetDeviceProperties(&properties, device), "cudaGetDeviceProperties");
        std::cout << "device: " << properties.name << " · " << properties.multiProcessorCount << " SMs\n";
        std::cout << "mode: " << (targetHex.empty() ? "benchmark" : "seal search") << " · blocks " << blocks
                  << " · threads " << threads << " · iterations " << iterations << "\n";

        const unsigned long long notFound = ~0ULL;
        check(cudaMemcpy(deviceResult, &notFound, sizeof(notFound), cudaMemcpyHostToDevice), "initialize result");
        const uint64_t attemptsPerLaunch = static_cast<uint64_t>(blocks) * threads * iterations;
        uint64_t attempts = 0;
        uint64_t base = 0;
        unsigned long long found = notFound;
        const auto started = std::chrono::steady_clock::now();
        auto report = started;
        while (true) {
            mineKernel<<<blocks, threads>>>(devicePreHash, deviceTarget, base, iterations, deviceResult);
            check(cudaGetLastError(), "mineKernel launch");
            check(cudaDeviceSynchronize(), "mineKernel synchronization");
            attempts += attemptsPerLaunch;
            base += attemptsPerLaunch;
            const auto now = std::chrono::steady_clock::now();
            const double elapsed = std::chrono::duration<double>(now - started).count();
            if (!targetHex.empty()) {
                check(cudaMemcpy(&found, deviceResult, sizeof(found), cudaMemcpyDeviceToHost), "copy result");
                if (found != notFound) break;
            }
            if (now - report >= std::chrono::seconds(5)) {
                std::cout << "progress: " << static_cast<uint64_t>(elapsed) << " s · " << std::fixed << std::setprecision(3)
                          << attempts / elapsed / 1e9 << " GH/s · " << attempts << " hashes\n";
                report = now;
            }
            if (elapsed >= seconds) break;
        }
        const double elapsed = std::chrono::duration<double>(std::chrono::steady_clock::now() - started).count();
        std::cout << "result: " << attempts << " hashes in " << std::fixed << std::setprecision(3) << elapsed
                  << " s · sustained " << attempts / elapsed / 1e9 << " GH/s\n";
        if (found != notFound) {
            const auto digest = referenceHash(preHashBytes, found);
            const auto words = bigEndianWords(std::vector<uint8_t>(digest.begin(), digest.end()));
            bool valid = true;
            for (size_t index = 0; index < 8; ++index) {
                if (words[index] < target[index]) break;
                if (words[index] > target[index]) valid = false;
                if (!valid) break;
            }
            if (!valid) throw std::runtime_error("GPU returned an invalid seal");
            std::cout << "seal: " << sealHex(found) << " · CPU target verification passed\n";
        }
        cudaFree(devicePreHash);
        cudaFree(deviceTarget);
        cudaFree(deviceResult);
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "error: " << error.what() << "\n";
        return 1;
    }
}
