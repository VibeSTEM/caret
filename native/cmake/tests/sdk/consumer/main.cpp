// 验证消费端从 yuki-kit 静态 SDK 提供头文件、静态库并执行 GoogleTest 用例。

#include <gtest/gtest.h>

TEST(GoogleTestSdk, LinksAndRuns) { EXPECT_EQ(2 + 2, 4); }
